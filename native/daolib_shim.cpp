// The C ABI of daolib_shim.h over DAOLib's core: each handle holds the bytes
// it was parsed from and the core's view of them, with its strings converted
// to UTF-8 once, at parse, so an accessor is a lookup.
#include "daolib_shim.h"
#include "physx_queries.h"
#include <limits>

#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#include <shlobj.h>
#include <atomic>

#include "dao/core/Anb.h"
#include "dao/core/Area.h"
#include "dao/core/Campaign.h"
#include "dao/core/Character.h"
#include "dao/core/Clip.h"
#include "dao/core/Ctab.h"
#include "dao/core/FrameEffect.h"
#include "dao/core/Gad.h"
#include "dao/core/Collision.h"
#include "dao/core/Conversation.h"
#include "dao/core/Cutscene.h"
#include "dao/core/WalkPatch.h"
#include "dao/core/TalkTable.h"
#include "dao/core/TalkTables.h"
#include "dao/core/Dds.h"
#include "dao/core/Effect.h"
#include "dao/core/Erf.h"
#include "dao/core/FaceFx.h"
#include "dao/core/Fev.h"
#include "dao/core/Fsb.h"
#include "dao/core/GdaFile.h"
#include "dao/core/GdaHash.h"
#include "dao/core/Gff3.h"
#include "dao/core/generated/Gff3Schema.h"
#include "dao/core/M2da.h"
#include "dao/core/Morph.h"
#include "dao/core/MorphConfig.h"
#include "dao/core/Ncs.h"
#include "dao/core/Gff4.h"
#include "dao/core/Wind.h"
#include "dao/core/HeadPreset.h"
#include "dao/core/Grid.h"
#include "dao/core/Install.h"
#include "dao/core/ReadError.h"
#include "dao/core/Ldf.h"
#include "dao/core/Level.h"
#include "dao/core/MaterialDefinition.h"
#include "dao/core/MaterialObject.h"
#include "dao/core/MaterialState.h"
#include "dao/core/Model.h"
#include "dao/core/SubmissionProgram.h"
#include "dao/core/Plot.h"
#include "dao/core/Profile.h"
#include "dao/core/Savegame.h"
#include "dao/core/SaveMeta.h"
#include "dao/core/Stage.h"
#include "dao/generated/ScriptConstants.h"

#include <Windows.h>

#include <algorithm>
#include <array>
#include <cctype>
#include <cmath>
#include <cstring>
#include <cwctype>
#include <exception>
#include <filesystem>
#include <map>
#include <string_view>
#include <memory>
#include <mutex>
#include <set>
#include <optional>
#include <span>
#include <stdexcept>
#include <string>
#include <tuple>
#include <type_traits>
#include <variant>
#include <vector>

namespace core = dao::core;

namespace
{

thread_local std::string lastError;

void Fail(std::string what)
{
    lastError = std::move(what);
}

std::string Utf8(std::wstring_view wide)
{
    if (wide.empty())
        return {};
    const int size = WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), nullptr, 0,
                                         nullptr, nullptr);
    std::string out(static_cast<std::size_t>(size), '\0');
    WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), out.data(), size, nullptr, nullptr);
    return out;
}

std::wstring Wide(const char *utf8)
{
    if (!utf8 || !*utf8)
        return {};
    const int size = MultiByteToWideChar(CP_UTF8, 0, utf8, -1, nullptr, 0);
    if (size <= 1)
        return {};
    std::wstring out(static_cast<std::size_t>(size - 1), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, utf8, -1, out.data(), size);
    return out;
}

std::filesystem::path PathOf(const char *utf8)
{
    if (!utf8 || !*utf8)
        return {};
    const std::u8string text(reinterpret_cast<const char8_t *>(utf8));
    return std::filesystem::path(text);
}

std::vector<std::byte> Copied(const uint8_t *data, size_t len)
{
    std::vector<std::byte> bytes(len);
    if (len)
        std::memcpy(bytes.data(), data, len);
    return bytes;
}

// The bytes and the GFF4 file over them: the file keeps a view, so both live in one place that
// does not move (a handle is only ever reached through its pointer).
struct Parsed
{
    std::vector<std::byte> bytes;
    std::optional<core::gff4::File> file;

    bool Parse(const uint8_t *data, size_t len, const char *what)
    {
        bytes = Copied(data, len);
        file = core::gff4::File::Parse(bytes);
        if (!file)
            Fail(std::string("not a GFF4 file: ") + what);
        return file.has_value();
    }
};

// What dl_last_error begins with when core threw ReadError (daolib_shim.h says so).
constexpr const char *kReadErrorPrefix = "read error: ";

template <class F> auto Guard(F &&body) -> decltype(body())
{
    try
    {
        return body();
    }
    catch (const core::ReadError &e)
    {
        // A file that is there but cannot be read (DAOLib b2f1c21), never a missing file: the text begins with
        // kReadErrorPrefix, by which daolib-sys tells it (Error::is_read_error).
        Fail(std::string(kReadErrorPrefix) + e.what());
    }
    catch (const std::exception &e)
    {
        Fail(e.what());
    }
    catch (...)
    {
        Fail("an unknown C++ exception");
    }
    return {};
}

} // namespace

struct dl_index
{
    std::unique_ptr<core::install::Index> index;
    std::vector<std::string> names;
    // Animation trees by file name in lower case, as asked for.
    mutable std::mutex treesLock;
    mutable std::map<std::string, std::optional<core::anb::Tree>> trees;
};

struct dl_conversation
{
    std::vector<std::byte> bytes; // the file, which the conversation reads from
    std::optional<core::ConversationFile> file;
    struct Line
    {
        core::ConversationLine line;
        std::string speaker, listener, conditionPlot, conditionScript, actionPlot, actionScript;
        std::vector<std::string> switchTags; // its switches' tags in UTF-8, in their order
        std::string cutscene, stage;          // its cut's name and stage in UTF-8
        std::string slideShowTexture;         // its slideshow picture in UTF-8
    };
    std::vector<std::optional<Line>> lines;
    std::vector<std::uint32_t> starts;
    std::string voiceBank; // ConversationVOBank (12004), in UTF-8
    core::ConversationEnd end;
    std::string endPlot, endScript; // its end action's plot and script (12003), in UTF-8
};

struct dl_walk_patches
{
    std::vector<core::navigation::Grid> patches;
};

struct dl_cutscene
{
    core::cutscene::Cutscene cutscene;
    std::string endScript, area, blendTree, stage, henchmanTag;
    // Each actor's and each action's text in UTF-8, as the C structs hand it out.
    struct ActionText
    {
        std::string kind, animation, voBank, sound, tag, lookAt, effect, movie;
        std::vector<std::string> parameters; // AFBE: each parameter's name
    };
    struct ActorText
    {
        std::string name, model, creature, mappingTag;
        std::vector<ActionText> actions;
    };
    std::vector<ActorText> actors;
};

// A cutscene as a handle, its text made UTF-8 once.
static dl_cutscene *CutsceneHandle(core::cutscene::Cutscene cutscene)
{
    auto out = std::make_unique<dl_cutscene>();
    out->cutscene = std::move(cutscene);
    const auto &c = out->cutscene;
    out->endScript = Utf8(c.endScript);
    out->area = Utf8(c.area);
    out->blendTree = Utf8(c.blendTree);
    out->stage = Utf8(c.stage);
    out->henchmanTag = Utf8(c.henchmanTag);
    for (const auto &actor : c.actors)
    {
        dl_cutscene::ActorText text{Utf8(actor.name), Utf8(actor.model), Utf8(actor.creature), Utf8(actor.mappingTag),
                                    {}};
        for (const auto &a : actor.actions)
        {
            text.actions.push_back({a.kind, Utf8(a.animation), Utf8(a.voBank), Utf8(a.sound), Utf8(a.tag),
                                    Utf8(a.lookAt), Utf8(a.effect), Utf8(a.movie), {}});
            for (const auto &p : a.parameters)
                text.actions.back().parameters.push_back(Utf8(p.name));
        }
        out->actors.push_back(std::move(text));
    }
    // The henchman's actions (CutsceneHenchmanActions) are texted as one more actor's, at the index after the last.
    dl_cutscene::ActorText henchman;
    for (const auto &a : c.henchmanActions)
    {
        henchman.actions.push_back({a.kind, Utf8(a.animation), Utf8(a.voBank), Utf8(a.sound), Utf8(a.tag),
                                    Utf8(a.lookAt), Utf8(a.effect), Utf8(a.movie), {}});
        for (const auto &p : a.parameters)
            henchman.actions.back().parameters.push_back(Utf8(p.name));
    }
    out->actors.push_back(std::move(henchman));
    return out.release();
}

struct dl_talk
{
    std::vector<std::byte> bytes;
    std::optional<core::TalkTableFile> file;
    std::string last;
};

// The talk tables of an index in the game's order, read (core's install::Strings, DAOLib #106).
struct dl_strings
{
    std::optional<core::install::Strings> strings;
};

struct dl_campaign
{
    core::campaign::Campaign campaign;
    std::string script, entryArea;
    std::vector<std::string> names, texts, packages;
    // Each area of the tree: its resref, its tag, and its area list (the tag of the root's child
    // it is under, its own for an area at the top).
    std::vector<std::array<std::string, 3>> areas;
};

struct dl_ldf
{
    dao::core::ldf::Ldf ldf;
    std::string scratch; // the last parameter written out
};

struct dl_plot
{
    core::plot::Plot plot;
    struct Flag
    {
        std::string name, areaLocationTag, offerId;
        std::vector<std::string> assistTags; // PlotAssistList's tags (13020), in the file's order
    };
    std::string resref, guid, script, journalImage, parent, parentGuid;
    std::vector<Flag> flags; // the flags' text in UTF-8, by index
};

struct dl_ncs
{
    core::ncs::Script script;
    std::string disassembly;
};

struct dl_cube
{
    core::dds::Cube cube;
};

struct dl_character
{
    core::character::Character character;
    std::int32_t appearance = 0;
    std::int32_t gender = 1;
    std::string model, prefix, headMorph, neck, helmet;
    std::string headModels[4];
    std::string tints[7];
    std::vector<std::string> body;
    std::vector<std::int32_t> slots;
    std::vector<std::string> weapons, sheathed, drawn;
    std::vector<std::int32_t> weaponHeraldry;
};

struct dl_bytes
{
    std::vector<std::byte> bytes;
};

struct dl_mesh
{
    Parsed parsed;
    core::model::Mesh mesh;
    std::vector<std::string> names;
};

struct dl_model
{
    Parsed parsed;
    core::model::Hierarchy hierarchy;
    std::string name;
    std::string meshFile;
    struct NodeText
    {
        std::string name, kind, chunk, material, part;
    };
    std::vector<NodeText> text;
};

struct dl_room
{
    Parsed parsed;
    core::level::Room room;
    struct PartText
    {
        std::string name, atlas;
    };
    std::vector<std::string> files;
    std::vector<std::string> instanceIds; // each placed model's EnvModelInstanceID
    std::vector<std::string> defaultAnimations; // each placed model's EnvModelDefaultAnimation
    std::vector<std::string> blendTrees;        // each placed model's EnvModelBlendTreeName
    std::vector<std::vector<PartText>> parts;
    std::vector<std::vector<std::string>> paramNames; // each placed model's user params' names
};

struct dl_room_anim_tree
{
    core::anb::RoomTree tree;
    std::vector<std::string> files; // each node's clip in UTF-8, in the tree's order
};

struct dl_mao
{
    core::mao::MaterialObject mao;
};

struct dl_stage
{
    Parsed parsed;
    core::stage::Stage stage;
    std::vector<std::string> placeTags, placeCameras;
    std::vector<std::string> cameraTags, cameraFrom, cameraAt, cameraAtSecond;
};

struct dl_layout
{
    Parsed parsed;
    core::level::Layout layout;
    std::vector<std::string> lampNames;
    std::vector<std::string> probeCubes;
};

struct dl_materials
{
    core::erf::Archive archive;
    // VideoOptions.GraphicsDetailLevel, 0 to 3: the level SelectTechnique takes its blocks by.
    std::atomic<int> detail{3};
    // The draw-order program the camera draws through (dadefaultsub, subqueuefiles.erf; core's SubmissionProgram.h),
    // the fallback where the file is missing or bad.
    core::sub::Program program;
    // states.erf, which holds the render states a pass names (<name>.sta.xml).
    std::optional<core::erf::Archive> states;
    // shaders.erf, which holds the compiled shaders a pass names (<name>.fxo): their constant tables say which sampler
    // register each texture is bound to.
    std::optional<core::erf::Archive> shaders;
    // The definitions, states and shader tables read so far, by lower-case name (the nullopt for a name that was not
    // there or not parsed), kept so an object's pass, group and state share one read. std::map nodes do not move.
    mutable std::mutex lock;
    mutable std::map<std::string, std::optional<core::mat::Definition>> definitions;
    mutable std::map<std::string, std::optional<core::sta::State>> stateFiles;
    mutable std::map<std::string, std::optional<core::ctab::Table>> shaderTables;
};

struct dl_pass
{
    struct Param
    {
        std::string name, type, defaultValue;
        // The value the parameter holds when the material object leaves it out (ApplyParamDefaults, 0x005028C0):
        // numbers separated by spaces; a texture's default name; empty where nothing is set.
        std::string unset;
        bool internal = false;
        // A texture's sampler unit in the pass's pixel shader (-1 where the shader samples no such texture), and the
        // sampler states the pass draws it under there (core's sta::Effective over that unit; `samplerSet` 0 where
        // nothing sets a type).
        int unit = -1;
        std::array<uint32_t, core::sta::kSamplerTypes> sampler{};
        std::array<uint8_t, core::sta::kSamplerTypes> samplerSet{};
    };
    std::string vertexShader, pixelShader, state, renderClass;
    std::vector<Param> parameters;
};

struct dl_level
{
    Parsed parsed;
    core::level::LevelLayout layout;
    std::string skyDome;
    std::vector<std::string> roomFiles;
    struct Effect
    {
        std::string name;
        std::vector<std::pair<std::string, float>> parameters;
    };
    std::vector<Effect> effects;
    std::vector<std::string> trees;
    std::string globalWind;
};

struct dl_gff4
{
    Parsed parsed;

    // The struct a path of struct fields names, from the top.
    std::optional<core::gff4::Struct> At(const uint32_t *path, uint32_t depth) const
    {
        auto at = parsed.file->Root();
        for (uint32_t i = 0; at && i < depth; ++i)
            at = at->Child(path[i]);
        return at;
    }
};

struct dl_g4e
{
    core::gff4::Editor editor;
};

namespace
{
core::gff4::Struct StructOf(const dl_g4s &s)
{
    return core::gff4::Struct(*s.gff->parsed.file, static_cast<std::size_t>(s.index),
                              static_cast<std::size_t>(s.at));
}
dl_g4s HandleOf(const dl_gff4 *gff, const core::gff4::Struct &s)
{
    return dl_g4s{gff, s.Index(), s.Offset()};
}
} // namespace

struct dl_grid
{
    core::navigation::Grid grid;
};

// -- Collision: decoded meshes and analytic placeables queried by CPU PhysX, preserving DAO masks and metadata.

namespace
{
using Tri = core::Triangle;
using Pose = core::collision::Pose;

Pose PoseOf(const std::array<float, 4> &q, const core::Point &t)
{
    const float x = q[0], y = q[1], z = q[2], w = q[3];
    const float n = std::sqrt(x * x + y * y + z * z + w * w);
    Pose pose;
    pose.translation = t;
    if (n < 1e-6F)
        return pose;
    const float a = x / n, b = y / n, c = z / n, d = w / n;
    pose.rotation = {1 - 2 * (b * b + c * c), 2 * (a * b - c * d),     2 * (a * c + b * d),
                     2 * (a * b + c * d),     1 - 2 * (a * a + c * c), 2 * (b * c - a * d),
                     2 * (a * c - b * d),     2 * (b * c + a * d),     1 - 2 * (a * a + b * b)};
    return pose;
}

// A rotation matrix's quaternion (x, y, z, w; Shepperd's method), for the C side's shapes: core poses a shape as a
// matrix (core::collision::LocalPoseOf), the C struct carries a quaternion.
std::array<float, 4> QuaternionOf(const std::array<float, 9> &r)
{
    const float trace = r[0] + r[4] + r[8];
    if (trace > 0)
    {
        const float s = std::sqrt(trace + 1.0F) * 2.0F;
        return {(r[7] - r[5]) / s, (r[2] - r[6]) / s, (r[3] - r[1]) / s, 0.25F * s};
    }
    if (r[0] > r[4] && r[0] > r[8])
    {
        const float s = std::sqrt(1.0F + r[0] - r[4] - r[8]) * 2.0F;
        return {0.25F * s, (r[1] + r[3]) / s, (r[2] + r[6]) / s, (r[7] - r[5]) / s};
    }
    if (r[4] > r[8])
    {
        const float s = std::sqrt(1.0F + r[4] - r[0] - r[8]) * 2.0F;
        return {(r[1] + r[3]) / s, 0.25F * s, (r[5] + r[7]) / s, (r[2] - r[6]) / s};
    }
    const float s = std::sqrt(1.0F + r[8] - r[0] - r[4]) * 2.0F;
    return {(r[2] + r[6]) / s, (r[5] + r[7]) / s, 0.25F * s, (r[3] - r[1]) / s};
}

// Cooked PhysX meshes, one for each distinct (bits0, room, sound): the room and sound are the .opf's actor
// record's that the shape's actor points at (-1 and 0 for a placeable's shapes and an actor without a record).
struct MaskedMeshes
{
    using Key = std::tuple<std::uint32_t, std::int32_t, std::int32_t>;
    std::map<Key, std::vector<Tri>> pending;
    struct Entry
    {
        std::uint32_t bits0;
        std::int32_t room;
        std::int32_t sound;
        std::shared_ptr<const paragon::physics::Mesh> mesh;
        // Where the mesh is: identity for the level's, baked into world space; a placeable's mesh shape is cooked once
        // in its own frame and shared by every placement of its model, posed here.
        Pose pose{};
    };
    std::vector<Entry> entries;

    void Add(std::uint32_t bits0, std::int32_t room, std::int32_t sound, const std::vector<Tri> &local,
             const Pose &pose)
    {
        auto &to = pending[{bits0, room, sound}];
        for (const auto &t : local)
        {
            const Tri placed{core::collision::Apply(pose, t.a), core::collision::Apply(pose, t.b),
                             core::collision::Apply(pose, t.c)};
            to.push_back(placed);
        }
    }

    void AddShared(std::uint32_t bits0, std::shared_ptr<const paragon::physics::Mesh> mesh, const Pose &pose)
    {
        entries.push_back({bits0, -1, 0, std::move(mesh), pose});
    }

    void Build()
    {
        for (auto &[key, tris] : pending)
            if (!tris.empty())
                entries.push_back({std::get<0>(key), std::get<1>(key), std::get<2>(key),
                                   std::make_shared<const paragon::physics::Mesh>(tris), Pose{}});
        pending.clear();
    }
};
} // namespace

struct dl_shapes
{
    std::vector<core::collision::Shape> shapes;
    std::vector<std::string> nodes;
};

// Analytic primitives retain their metadata without generating faceted raycast proxies.
struct Solid
{
    std::uint32_t bits0 = 0;
    core::collision::Kind kind = core::collision::Kind::Unknown;
    core::Point dimensions{};
    float radius = 0;
    float height = 0;
    core::collision::Pose pose;
    std::int32_t room = -1;
    std::int32_t sound = 0;
};

std::shared_ptr<const paragon::physics::Bounds> SolidIndex(const std::vector<Solid> &solids)
{
    std::vector<paragon::physics::WorldBounds> bounds;
    bounds.reserve(solids.size());
    for (const auto &s : solids)
        bounds.push_back(paragon::physics::BoundsOf(s.kind, s.dimensions, s.radius, s.height, s.pose));
    return std::make_shared<const paragon::physics::Bounds>(bounds);
}

struct dl_collision
{
    MaskedMeshes level;
    std::vector<Solid> solids;
    std::shared_ptr<const paragon::physics::Bounds> solidIndex = SolidIndex(solids);
    struct Prop
    {
        MaskedMeshes meshes;
        std::vector<Solid> solids;
        std::shared_ptr<const paragon::physics::Bounds> solidIndex;
        bool enabled = true;
        // The groups mask written over every shape's (PhysicsActor::SetGroupsMask 0x0081E5F0, as a door's
        // CCPlaceable::SetCollisionBlocking 0x0074D350 writes it); 0 keeps each shape's own.
        std::uint32_t mask = 0;
        // The model's sound material (its first top node's MMHNodeSoundMaterial, Hierarchy::SoundMaterial; 0 with none).
        std::int32_t soundMaterial = 0;
        // Where it is placed, and its kinematic shapes (cobj MMHNodeCollisionObjType 1): each one's solid, the node it
        // hangs under (lower case) and its pose under that node, so that it follows the node as the node moves
        // (dl_collision_prop_set_node_pose; DAOLib dev/COLLISION.md section 2).
        core::collision::Pose placed;
        struct Follower
        {
            std::size_t solid = 0;
            std::string node;
            core::collision::Pose inner;
            // Its kinematic actor in the controller scene as last built, none before or while the prop is off.
            std::optional<std::size_t> actor;
        };
        std::vector<Follower> followers;
        std::vector<std::string> nodes;
    };
    std::vector<Prop> props;
    size_t triangles = 0;
    // Cooked mesh shapes of placeables' models, each once: keyed by the hash of the model's .phy bytes and the shape's
    // place in ShapesOf, so that placeables of one model share a cooking.
    std::map<std::pair<std::size_t, std::size_t>, std::shared_ptr<const paragon::physics::Mesh>> meshCache;
    std::unique_ptr<paragon::physics::ControllerScene> controllerScene;
};

namespace
{
// The box `PhysicsScene::OverlapCapsule` (0x0082EC20) asks each mesh it is reported to meet a triangle of: centred
// between the caps' centres, half sizes (radius, radius, p1.z - p0.z), made at 0x0082EDE5-0x0082EEC9 (DAOLib #345).
struct CapsuleBox
{
    core::Point centre;
    core::Point half;
};

CapsuleBox BoxOf(const core::Capsule &capsule)
{
    return {{(capsule.p0[0] + capsule.p1[0]) * 0.5F, (capsule.p0[1] + capsule.p1[1]) * 0.5F,
             (capsule.p0[2] + capsule.p1[2]) * 0.5F},
            {capsule.radius, capsule.radius, capsule.p1[2] - capsule.p0[2]}};
}

// Whether a capsule overlaps a shape the mask meets: the level's and the enabled placeables', a sphere, box or capsule
// as a solid, a mesh by its triangles (DAOLib #233), and where `box` is given a mesh only where a triangle also meets
// that box (OverlapCapsule's second test, 0x0082EF16-0x0082EF3C; the sweep's start and the sphere query have none).
bool CapsuleMeets(const dl_collision &c, const core::Capsule &capsule, std::uint32_t mask,
                  const std::optional<CapsuleBox> &box = std::nullopt)
{
    auto meets = [&](const MaskedMeshes &trees, const std::vector<Solid> &solids, const paragon::physics::Bounds &index,
                     std::uint32_t over) {
        auto bits = [over](std::uint32_t own) { return over != 0 ? over : own; };
        for (const auto &tree : trees.entries)
            if (core::collision::Meets(bits(tree.bits0), mask) && tree.mesh->Overlaps(capsule, tree.pose) &&
                (!box || tree.mesh->MeetsBox(box->centre, box->half, tree.pose)))
                return true;
        for (const auto at : index.Overlap(capsule))
        {
            const auto &s = solids[at];
            if (core::collision::Meets(bits(s.bits0), mask) &&
                paragon::physics::Overlaps(capsule, s.kind, s.dimensions, s.radius, s.height, s.pose))
                return true;
        }
        return false;
    };
    if (meets(c.level, c.solids, *c.solidIndex, 0))
        return true;
    for (const auto &prop : c.props)
        if (prop.enabled && meets(prop.meshes, prop.solids, *prop.solidIndex, prop.mask))
            return true;
    return false;
}

// The edge angle the engine's ray report writes for a ray that asks for it (Physics::RaycastReportAll::onHit 0x00828400,
// record +0x30, which SoundOcclusionCache::Query 0x00A2C700 divides by 45): in degrees, for a sphere, a box (capped at 45)
// and a capsule; 0 for any other shape. DAOLib dev/AUDIO.md, "Occlusion".
using Vec3 = std::array<float, 3>;
Vec3 Minus(const Vec3 &a, const Vec3 &b) { return {a[0] - b[0], a[1] - b[1], a[2] - b[2]}; }
Vec3 Plus(const Vec3 &a, const Vec3 &b) { return {a[0] + b[0], a[1] + b[1], a[2] + b[2]}; }
Vec3 Times(const Vec3 &a, float k) { return {a[0] * k, a[1] * k, a[2] * k}; }
float Dot(const Vec3 &a, const Vec3 &b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }
// Vector3::Normalized 0x00451A30: a squared length of 1e-6 (the float at 0x00AE7094) or less, zero included, gives (1, 0, 0)
// (0x00451A64); a longer vector is multiplied by the float reciprocal of its length (0x00451AB1 to 0x00451ADA).
Vec3 Unit(const Vec3 &a)
{
    const float squared = a[2] * a[2] + (a[1] * a[1] + a[0] * a[0]);
    if (squared <= 1e-6F)
        return {1.0F, 0.0F, 0.0F};
    return Times(a, 1.0F / std::sqrt(squared));
}
// Vector::AngleBetweenUnitDegrees: the arc cosine of the dot product, in degrees (inferred from its name).
float AngleBetweenUnitDegrees(const Vec3 &a, const Vec3 &b)
{
    return std::acos(std::clamp(Dot(a, b), -1.0F, 1.0F)) * (180.0F / 3.14159265358979F);
}

// Geometry::AngleToSphereEdgeDegrees 0x008220D0: the point of the ray (start to end) nearest the centre, the sphere's
// surface point on the line from the centre through it, and the angle at the start between the ray and that point.
float AngleToSphereEdgeDegrees(const Vec3 &start, const Vec3 &end, const Vec3 &centre, float radius)
{
    const Vec3 d = Minus(end, start);
    const float u = Dot(Minus(centre, start), d) / Dot(d, d);
    const Vec3 onRay = Plus(start, Times(d, u));
    const Vec3 out = Unit(Minus(onRay, centre));
    const Vec3 edge = Plus(centre, Times(out, radius));
    return AngleBetweenUnitDegrees(Unit(Minus(edge, start)), Unit(d));
}

float EdgeAngleDegrees(const Solid &s, const Vec3 &start, const Vec3 &end, const Vec3 &hit)
{
    const auto &r = s.pose.rotation;
    const Vec3 centre{s.pose.translation[0], s.pose.translation[1], s.pose.translation[2]};
    // The pose's columns (DAO stores rows): the shape's local axes in the level.
    const Vec3 axes[3] = {{r[0], r[3], r[6]}, {r[1], r[4], r[7]}, {r[2], r[5], r[8]}};
    switch (s.kind)
    {
    case core::collision::Kind::Sphere:
        return AngleToSphereEdgeDegrees(start, end, centre, s.radius);
    case core::collision::Kind::Capsule: {
        // The ray's point nearest the centre, measured along the axis (local y) and divided by the ray's end measured
        // the same way (0x00828844-0x008288C0: the numerator's three products of the nearest point less the centre, the
        // denominator's three of the end, esp+0x84..0x8C, less the centre, `FDIVRP` at 0x008288C0; the byte-matched
        // source has it so too), then held to the capsule's height either way (`NxCapsuleShape::getHeight`; a quotient
        // that is not below the height, a NaN among them, is the height: 0x008288CA-0x008288F5); the sphere test against
        // the axis' point there with the radius. The axis is taken as the centre plus it less the centre (0x00828848,
        // 0x0082884F), as the exe rounds it.
        const Vec3 d = Minus(end, start);
        const float u = Dot(Minus(centre, start), d) / Dot(d, d);
        const Vec3 onRay = Plus(start, Times(d, u));
        const Vec3 axis = Minus(Plus(centre, axes[1]), centre);
        float t = Dot(Minus(onRay, centre), axis) / Dot(Minus(end, centre), axis);
        if (!(t < s.height))
            t = s.height;
        if (!(-s.height < t))
            t = -s.height;
        return AngleToSphereEdgeDegrees(start, end, Plus(centre, Times(axes[1], t)), s.radius);
    }
    case core::collision::Kind::Box: {
        const Vec3 d = Minus(end, start);
        const float u = Dot(Minus(centre, start), d) / Dot(d, d);
        const Vec3 line = Plus(start, Times(d, u));
        const Vec3 side = Unit(Minus(centre, line));
        Vec3 corner[8];
        float key[8];
        for (int i = 0; i < 8; ++i)
        {
            Vec3 p = centre;
            for (int k = 0; k < 3; ++k)
                p = Plus(p, Times(axes[k], ((i >> k) & 1 ? -1.0F : 1.0F) * s.dimensions[k]));
            corner[i] = p;
            // The corner's reach along the (unnormalised) ray, signed by its side of the ray's line.
            key[i] = Dot(side, Minus(p, line)) >= 0 ? Dot(d, Minus(p, start)) : -Dot(d, Minus(p, start));
        }
        float high = 0, low = 0;
        int high_at = 0, low_at = 0;
        for (int i = 0; i < 8; ++i)
        {
            if (key[i] > high)
                high = key[i], high_at = i;
            if (key[i] < low)
                low = key[i], low_at = i;
        }
        // The exe takes the corner of the highest key when that is no more than the lowest's magnitude, else the lowest
        // (0x00828400, as the decompile reads it: the smaller magnitude of the two).
        const int pick = high <= -low ? high_at : low_at;
        float angle = 45.0F;
        const Vec3 toHit = Unit(Minus(hit, start));
        for (int k = 0; k < 3; ++k)
        {
            const Vec3 e = Minus(corner[pick ^ (1 << k)], corner[pick]);
            const float t = Dot(Minus(hit, corner[pick]), e) / Dot(e, e);
            if (t < 0.0F || t > 1.0F)
                continue;
            const Vec3 q = Plus(corner[pick], Times(e, t));
            angle = std::min(angle, AngleBetweenUnitDegrees(Unit(Minus(q, start)), toHit));
        }
        return angle;
    }
    default:
        return 0.0F;
    }
}

bool NearestHit(const dl_collision &c, const core::Point &from, const core::Point &dir, std::uint32_t mask, float least,
                float most, dl_collision_hit &hit, bool *back = nullptr)
{
    bool found = false;
    float best = most;
    auto keep = [&](const std::optional<paragon::physics::RayHit> &h, std::uint32_t bits, std::int32_t room,
                    std::int32_t sound, std::int32_t prop, const Solid *solid = nullptr) {
        if (!h || h->distance > best)
            return;
        best = h->distance;
        hit.distance = h->distance;
        hit.bits0 = bits;
        hit.room = room;
        hit.sound = sound;
        hit.prop = prop;
        std::copy(h->point.begin(), h->point.end(), hit.point);
        std::copy(h->normal.begin(), h->normal.end(), hit.normal);
        hit.edge_angle = 0;
        if (solid)
            hit.edge_angle = EdgeAngleDegrees(*solid, {from[0], from[1], from[2]},
                                              {from[0] + dir[0] * most, from[1] + dir[1] * most, from[2] + dir[2] * most},
                                              {h->point[0], h->point[1], h->point[2]});
        if (back)
            *back = h->back;
        found = true;
    };
    auto cast = [&](const MaskedMeshes &meshes, const std::vector<Solid> &solids, const paragon::physics::Bounds &index,
                    std::int32_t prop, std::uint32_t over, std::int32_t material) {
        auto bits = [over](std::uint32_t own) { return over != 0 ? over : own; };
        // A placeable's shape answers with its model's sound material (Physics::GetActorSoundMaterial 0x0081C4F0 for an
        // actor with an owner: the Object's +0x2F0, from the model's top node); the level's, with its actor record's.
        auto sound = [prop, material](std::int32_t own) { return prop >= 0 ? material : own; };
        for (const auto &entry : meshes.entries)
            if (core::collision::Meets(bits(entry.bits0), mask))
                keep(entry.mesh->Ray(from, dir, least, best, entry.pose), bits(entry.bits0), entry.room,
                     sound(entry.sound), prop);
        for (const auto at : index.Ray(from, dir, best))
        {
            const auto &shape = solids[at];
            if (core::collision::Meets(bits(shape.bits0), mask))
                keep(paragon::physics::Ray(from, dir, least, best, shape.kind, shape.dimensions, shape.radius,
                                           shape.height, shape.pose),
                     bits(shape.bits0), shape.room, sound(shape.sound), prop, &shape);
        }
    };
    cast(c.level, c.solids, *c.solidIndex, -1, 0, 0);
    for (size_t i = 0; i < c.props.size(); ++i)
        if (c.props[i].enabled)
            cast(c.props[i].meshes, c.props[i].solids, *c.props[i].solidIndex, static_cast<std::int32_t>(i),
                 c.props[i].mask, c.props[i].soundMaterial);
    return found;
}

// Preserve the asset mesh's vertices and winding. Primitive shapes never pass through this path.
std::vector<Tri> MeshTriangles(const core::collision::TriangleMesh *mesh)
{
    std::vector<Tri> local;
    if (mesh)
        for (const auto &t : mesh->triangles)
            if (t[0] < mesh->points.size() && t[1] < mesh->points.size() && t[2] < mesh->points.size())
                local.push_back({mesh->points[t[0]], mesh->points[t[1]], mesh->points[t[2]]});
    return local;
}

bool PrimitiveKind(core::collision::Kind kind)
{
    return kind == core::collision::Kind::Box || kind == core::collision::Kind::Sphere ||
           kind == core::collision::Kind::Capsule;
}
} // namespace

struct dl_clip
{
    core::clip::Clip clip;
    std::vector<std::string> nodes, whats;
};

struct dl_gad
{
    core::gad::Gad gad;
    core::gad::Summary summary;
};

struct dl_profile
{
    core::profile::Profile profile;
    std::vector<std::string> unlocked; // the current account's, as UTF-8
};

struct dl_ffx
{
    std::vector<core::ffx::Effect> effects;
};

struct dl_face_set
{
    core::facefx::AnimSet set;
    std::vector<const core::facefx::Anim *> anims;
    std::vector<std::string> names;
};

struct dl_face_actor
{
    core::facefx::Actor actor;
    std::vector<std::string> names;
};

struct dl_effect
{
    core::effect::Effect effect;
    std::vector<std::string> names, kinds;
    std::string remoteDecal; // the remote material's decal name (MMHRemoteMaterialDecalName); empty for none
    std::vector<std::vector<std::string>> exports; // each item's exports' names
    // Each emitter's texts (dl_effect_emitter_text), by item; empty for an item that is none.
    std::vector<std::array<std::string, 6>> texts;
};

struct dl_events
{
    std::vector<core::clip::Event> events;
    std::vector<std::string> texts;
};

struct dl_area
{
    core::area::Area area;

    // The variables of an object of a kind, or, for kind 6, of the area itself (its VarTable).
    const std::vector<core::area::Variable> *Vars(uint32_t kind, uint32_t at) const
    {
        if (kind == 6)
            return &area.variables;
        const auto *placed = Object(kind, at);
        return placed ? &placed->variables : nullptr;
    }

    // The placed part of an object of a kind, if there is one at that place.
    const core::area::Placed *Object(uint32_t kind, uint32_t at) const
    {
        switch (kind)
        {
        case 0:
            return at < area.creatures.size() ? &area.creatures[at].placed : nullptr;
        case 1:
            return at < area.placeables.size() ? &area.placeables[at].placed : nullptr;
        case 2:
            return at < area.waypoints.size() ? &area.waypoints[at].placed : nullptr;
        case 3:
            return at < area.stores.size() ? &area.stores[at] : nullptr;
        case 4:
            return at < area.stages.size() ? &area.stages[at] : nullptr;
        case 5:
            return at < area.triggers.size() ? &area.triggers[at].placed : nullptr;
        default:
            return nullptr;
        }
    }
};

// A creature or item template read through core's typed views (Gff3Schema.h): the file and its lists' entries,
// made once.
struct dl_template
{
    std::vector<std::byte> bytes;
    std::optional<core::gff3::File> file;
    int kind = 0;
    std::optional<core::templates::utc::Creature> creature;
    std::optional<core::templates::uti::Item> item;
    std::optional<core::templates::utp::Placeable> placeable;
    std::optional<core::templates::utm::Store> store;
    std::optional<core::templates::utt::Trigger> trigger;
    std::optional<core::templates::utc::AppearanceData> look;

    mutable std::once_flag made;
    mutable std::vector<core::templates::utc::AppearanceDataPartListEntry> parts;
    mutable std::vector<core::templates::utc::EquipItemListEntry> equipped;
    mutable std::vector<core::templates::utc::ItemListEntry> carried;
    mutable std::vector<core::templates::utc::VarTableEntry> creatureVars;
    mutable std::vector<core::templates::utc::TalentListEntry> talents;
    mutable std::vector<core::templates::utc::SpellListEntry> spells;
    mutable std::vector<core::templates::utc::SkillListEntry> skills;
    mutable std::vector<core::templates::uti::PropertiesListEntry> properties;
    mutable std::vector<core::templates::uti::VarTableEntry> itemVars;
    mutable std::vector<core::templates::utp::ItemListEntry> placeableItems;
    mutable std::vector<core::templates::utp::VarTableEntry> placeableVars;
    // A store's panels' items, the panels' in their order.
    mutable std::vector<core::templates::utm::StoreListEntryItemListEntry> stock;
    mutable std::vector<core::templates::utm::WillNotBuyEntry> willNotBuy;
    mutable std::vector<core::templates::utm::WillOnlyBuyEntry> willOnlyBuy;
    mutable std::vector<core::templates::utm::VarTableEntry> storeVars;
    mutable std::vector<core::templates::utt::VarTableEntry> triggerVars;

    void Make() const
    {
        std::call_once(made, [this] {
            if (creature)
            {
                if (look)
                    parts = look->PartList();
                equipped = creature->Equip_ItemList();
                carried = creature->ItemList();
                creatureVars = creature->VarTable();
                talents = creature->TalentList();
                spells = creature->SpellList();
                skills = creature->SkillList();
            }
            if (item)
            {
                properties = item->PropertiesList();
                itemVars = item->VarTable();
            }
            if (placeable)
            {
                placeableItems = placeable->ItemList();
                placeableVars = placeable->VarTable();
            }
            if (store)
            {
                for (const auto &panel : store->StoreList())
                    for (auto &entry : panel.ItemList())
                        stock.push_back(std::move(entry));
                willNotBuy = store->WillNotBuy();
                willOnlyBuy = store->WillOnlyBuy();
                storeVars = store->VarTable();
            }
            if (trigger)
                triggerVars = trigger->VarTable();
        });
    }
};

struct dl_gff3
{
    std::vector<std::byte> bytes;
    std::optional<core::gff3::File> file;

    // A path into a list's element reads that element alone (core's ListItem, DAOLib #207), so a creature template's
    // VarTable, three fields an entry, no longer makes the whole list for each field (issue #93); the shim's own list
    // cache is gone. Threads ask for the root: one lock.
    mutable std::mutex listsLock;
    mutable std::optional<core::gff3::Struct> root;

    // The struct holding the path's last label, and that label: "A/B[2]/C" is A, then B's third
    // element, then C's field.
    std::optional<std::pair<core::gff3::Struct, std::string>> Find(std::string_view path) const
    {
        {
            const std::scoped_lock held(listsLock);
            if (!root)
                root = file->Root();
        }
        if (!root)
            return std::nullopt;
        std::optional<core::gff3::Struct> here = *root;
        while (true)
        {
            const auto slash = path.find('/');
            std::string part(path.substr(0, slash));
            if (slash == std::string_view::npos)
                return std::make_pair(*here, part);
            const auto bracket = part.find('[');
            if (bracket != std::string::npos)
            {
                const auto index = std::stoul(part.substr(bracket + 1));
                here = here->ListItem(part.substr(0, bracket), index);
                if (!here)
                    return std::nullopt;
            }
            else
            {
                here = here->Child(part);
                if (!here)
                    return std::nullopt;
            }
            path = path.substr(slash + 1);
        }
    }
};

struct dl_morph
{
    core::morph::Morph morph;
    std::vector<std::string> parts, names, tints;
    // Each node's parameter names and textures in UTF-8, in the core's order.
    struct Strings
    {
        std::vector<std::string> texture_names, textures, vector_names, float_names;
    };
    std::vector<Strings> strings;
};

struct dl_morph_config
{
    core::preset::Config config;
};

struct dl_head_preset
{
    core::preset::Preset preset;
    std::vector<std::string> models; // the model weights' names in UTF-8, as dl_head_preset_model gives them
};

namespace
{

// A model's one mesh chunk as a head's composition reads it, from the install: its hierarchy (.mmh) names its mesh
// (.msh).
std::optional<core::preset::MeshVertices> HeadMeshOf(const dl_index *index, std::wstring_view model)
{
    // A resource's bytes by its name in lower case, the copy the game takes.
    const auto read = [&](std::string name) -> std::optional<std::vector<std::byte>> {
        for (auto &c : name)
            c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
        const auto *copies = index->index->Find(name);
        if (!copies)
            return std::nullopt;
        for (const auto &copy : *copies)
            if (index->index->Readable(copy))
                if (auto bytes = index->index->Read(copy))
                    return bytes;
        return std::nullopt;
    };
    const auto mmh = read(Utf8(model) + ".mmh");
    const auto hierarchyFile = mmh ? core::gff4::File::Parse(*mmh) : std::nullopt;
    const auto hierarchy = hierarchyFile ? core::model::HierarchyOf(*hierarchyFile) : std::nullopt;
    if (!hierarchy)
        return std::nullopt;
    auto meshName = Utf8(hierarchy->meshFile);
    if (meshName.find('.') == std::string::npos)
        meshName += ".msh";
    const auto msh = read(meshName);
    const auto meshFile = msh ? core::gff4::File::Parse(*msh) : std::nullopt;
    const auto mesh = meshFile ? core::model::MeshOf(*meshFile) : std::nullopt;
    if (!mesh || mesh->chunks.empty())
        return std::nullopt;
    const auto &chunk = mesh->chunks.front();
    const auto *positions = chunk.Find(core::model::Usage::Position);
    const auto *uvs = chunk.Find(core::model::Usage::TexCoord);
    if (!positions || !uvs)
        return std::nullopt;
    core::preset::MeshVertices out;
    for (const auto &p : core::model::Floats(chunk, *positions))
        out.positions.push_back({p[0], p[1], p[2]});
    for (const auto &t : core::model::Floats(chunk, *uvs))
        out.uvs.push_back({t[0], t[1]});
    if (out.uvs.size() != out.positions.size())
        return std::nullopt;
    return out;
}

} // namespace

struct dl_image
{
    core::dds::Image image;
};

extern "C"
{

    const char *dl_last_error(void)
    {
        return lastError.c_str();
    }

    int dl_selftest_read_error(void)
    {
        return Guard([&]() -> int { throw core::ReadError("cannot open selftest.uti: system error 5"); });
    }

    // -- The install

    dl_index *dl_index_build(const char *game, const char *documents, const char *cache)
    {
        return dl_index_build_copies(game, documents, cache, nullptr);
    }

    const char *dl_documents_folder(void)
    {
        thread_local std::string found;
        found.clear();
        PWSTR path = nullptr;
        if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_Documents, KF_FLAG_DEFAULT, nullptr, &path)) && path)
        {
            const auto utf8 = std::filesystem::path(path).u8string();
            found.assign(reinterpret_cast<const char *>(utf8.data()), utf8.size());
        }
        CoTaskMemFree(path);
        return found.c_str();
    }

    int dl_index_whole(const dl_index *index, const char *uid)
    {
        return index && index->index && uid && index->index->Whole(uid) ? 1 : 0;
    }

    uint32_t dl_index_addin_count(const dl_index *index)
    {
        return index && index->index ? static_cast<uint32_t>(index->index->AddIns().size()) : 0;
    }

    const char *dl_index_addin_name(const dl_index *index, uint32_t at)
    {
        if (!index || !index->index || at >= index->index->AddIns().size())
            return "";
        return index->index->AddIns()[at].name.c_str();
    }

    const char *dl_index_addin_title(const dl_index *index, uint32_t at, const char *locale)
    {
        if (!index || !index->index || at >= index->index->AddIns().size())
            return "";
        // AddInRecord::GetLocalizedText 0x005EDEE0: the Title's text in the options' Locale, en-us's for a locale it
        // has no slot for, never the DefaultText (core's TitleIn).
        thread_local std::string title;
        title = core::TitleIn(index->index->AddIns()[at], locale ? locale : "");
        return title.c_str();
    }

    void dl_settled_languages(const char *game, const char *locale, const char *voice, const char *setup,
                              const char **locale_out, const char **voice_out)
    {
        thread_local core::install::Languages settled;
        settled = core::install::SettledLanguages(PathOf(game), locale ? locale : "", voice ? voice : "",
                                                  setup ? setup : "");
        if (locale_out)
            *locale_out = settled.locale.c_str();
        if (voice_out)
            *voice_out = settled.voice.c_str();
    }

    const char *dl_setup_language(void)
    {
        thread_local std::string setup;
        setup = core::install::SetupLanguage();
        return setup.c_str();
    }

    dl_index *dl_index_build_copies(const char *game, const char *documents, const char *cache,
                                    const char *archive_copies)
    {
        return dl_index_build_quality(game, documents, cache, archive_copies, nullptr);
    }

    dl_index *dl_index_build_quality(const char *game, const char *documents, const char *cache,
                                     const char *archive_copies, const char *textures)
    {
        return dl_index_build_options(game, documents, cache, archive_copies, textures, nullptr, nullptr, nullptr);
    }

    dl_index *dl_index_build_options(const char *game, const char *documents, const char *cache,
                                     const char *archive_copies, const char *textures, const char *language,
                                     const char *voice, const char *campaign)
    {
        return Guard([&]() -> dl_index * {
            core::install::Options options;
            if (textures && *textures)
                options.textures = textures;
            // The options' Locale (+0x118), VOLanguage (+0x140) and the loaded campaign; none given keeps core's en-us,
            // the voice in the Locale's language and "Single Player", an empty campaign is none (the main menu).
            if (language && *language)
                options.language = language;
            if (voice && *voice)
                options.voice = voice;
            if (campaign)
                options.campaign = campaign;
            options.cache = PathOf(cache);
            options.archiveCopies = PathOf(archive_copies);
            auto built = core::install::Index::Build(PathOf(game), PathOf(documents), options);
            if (!built)
            {
                Fail("no install read");
                return nullptr;
            }
            auto out = std::make_unique<dl_index>();
            out->names.reserve(built->Resources().size());
            for (const auto &[name, copies] : built->Resources())
                out->names.push_back(name);
            out->index = std::move(built);
            return out.release();
        });
    }

    void dl_index_free(dl_index *index)
    {
        delete index;
    }

    size_t dl_index_resource_count(const dl_index *index)
    {
        return index->names.size();
    }

    const char *dl_index_resource_name(const dl_index *index, size_t at)
    {
        return at < index->names.size() ? index->names[at].c_str() : "";
    }

    int dl_index_has(const dl_index *index, const char *name)
    {
        return Guard([&]() -> int {
            const auto *copies = index->index->Find(name);
            if (!copies)
                return 0;
            for (const auto &copy : *copies)
            {
                using core::install::Unused;
                if (copy.unused != Unused::No && copy.unused != Unused::Level)
                    continue;
                if (index->index->Readable(copy))
                    return 1;
            }
            return 0;
        });
    }

    size_t dl_index_file(const dl_index *index, const char *name, char *out, size_t capacity)
    {
        return Guard([&]() -> size_t {
            const auto *copies = index->index->Find(name);
            if (!copies)
                return 0;
            // The first copy the game takes that is a file of its own (a folder source: the movies are never in an archive).
            for (const auto &copy : *copies)
            {
                const auto path = index->index->FileOf(copy);
                if (!path)
                    continue;
                const auto text = path->u8string();
                if (out && text.size() < capacity)
                {
                    std::memcpy(out, text.data(), text.size());
                    out[text.size()] = 0;
                }
                return text.size();
            }
            return 0;
        });
    }

    // Reads a resource's first usable copy; with `shipped`, passing over DAOLib plugins' overrides.
    static dl_bytes *ReadCopy(const dl_index *index, const char *name, bool shipped)
    {
        return Guard([&]() -> dl_bytes * {
            const auto *copies = index->index->Find(name);
            if (!copies)
            {
                Fail(std::string("no resource ") + name);
                return nullptr;
            }
            // The copies the game has come first; a level's own follow them, and count here as they
            // do once the level is loaded. Another language's or campaign's never do.
            for (const auto &copy : *copies)
            {
                using core::install::Unused;
                if (copy.unused != Unused::No && copy.unused != Unused::Level)
                    continue;
                if (shipped && index->index->Sources()[copy.source].kind == "plugin")
                    continue;
                if (!index->index->Readable(copy))
                    continue;
                if (auto bytes = index->index->Read(copy))
                    return new dl_bytes{std::move(*bytes)};
            }
            Fail(std::string("no readable copy of ") + name);
            return nullptr;
        });
    }

    dl_bytes *dl_index_read(const dl_index *index, const char *name)
    {
        return ReadCopy(index, name, false);
    }

    dl_bytes *dl_index_read_shipped(const dl_index *index, const char *name)
    {
        return ReadCopy(index, name, true);
    }

    const uint8_t *dl_bytes_data(const dl_bytes *bytes)
    {
        return reinterpret_cast<const uint8_t *>(bytes->bytes.data());
    }

    size_t dl_bytes_len(const dl_bytes *bytes)
    {
        return bytes->bytes.size();
    }

    void dl_bytes_free(dl_bytes *bytes)
    {
        delete bytes;
    }

    // -- Meshes

    dl_mesh *dl_mesh_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_mesh * {
            auto out = std::make_unique<dl_mesh>();
            if (!out->parsed.Parse(data, len, "mesh"))
                return nullptr;
            auto mesh = core::model::MeshOf(*out->parsed.file);
            if (!mesh)
            {
                Fail("not a mesh file");
                return nullptr;
            }
            out->mesh = std::move(*mesh);
            for (const auto &chunk : out->mesh.chunks)
                out->names.push_back(Utf8(chunk.name));
            return out.release();
        });
    }

    void dl_mesh_free(dl_mesh *mesh)
    {
        delete mesh;
    }

    uint32_t dl_mesh_chunk_count(const dl_mesh *mesh)
    {
        return static_cast<uint32_t>(mesh->mesh.chunks.size());
    }

    const char *dl_mesh_chunk_name(const dl_mesh *mesh, uint32_t chunk)
    {
        return chunk < mesh->names.size() ? mesh->names[chunk].c_str() : "";
    }

    uint32_t dl_mesh_chunk_vertex_count(const dl_mesh *mesh, uint32_t chunk)
    {
        return chunk < mesh->mesh.chunks.size() ? mesh->mesh.chunks[chunk].vertexCount : 0;
    }

    uint32_t dl_mesh_chunk_index_count(const dl_mesh *mesh, uint32_t chunk)
    {
        return chunk < mesh->mesh.chunks.size() ? mesh->mesh.chunks[chunk].indexCount : 0;
    }

    int dl_mesh_chunk_floats(const dl_mesh *mesh, uint32_t chunk, uint8_t usage, uint8_t usageIndex, float *out)
    {
        return Guard([&]() -> int {
            if (chunk >= mesh->mesh.chunks.size())
                return 0;
            const auto &c = mesh->mesh.chunks[chunk];
            const auto *element = c.Find(static_cast<core::model::Usage>(usage), usageIndex);
            if (!element)
                return 0;
            const auto values = core::model::Floats(c, *element);
            if (values.size() != c.vertexCount)
            {
                Fail("the chunk's vertices stop short");
                return 0;
            }
            std::memcpy(out, values.data(), values.size() * sizeof(values[0]));
            return 1;
        });
    }

    int dl_mesh_chunk_bounds(const dl_mesh *mesh, uint32_t chunk, float *out)
    {
        if (chunk >= mesh->mesh.chunks.size() || !mesh->mesh.chunks[chunk].bounds)
            return 0;
        const auto &bounds = *mesh->mesh.chunks[chunk].bounds;
        for (std::size_t i = 0; i < 3; ++i)
        {
            out[i] = bounds.boxMin[i];
            out[3 + i] = bounds.boxMax[i];
        }
        return 1;
    }

    int dl_mesh_chunk_format(const dl_mesh *mesh, uint32_t chunk, uint8_t usage, uint8_t usageIndex)
    {
        if (chunk >= mesh->mesh.chunks.size())
            return -1;
        const auto *element =
            mesh->mesh.chunks[chunk].Find(static_cast<core::model::Usage>(usage), usageIndex);
        return element ? static_cast<int>(element->format) : -1;
    }

    int dl_mesh_chunk_blend_indices(const dl_mesh *mesh, uint32_t chunk, int16_t *out)
    {
        return Guard([&]() -> int {
            if (chunk >= mesh->mesh.chunks.size())
                return 0;
            const auto &c = mesh->mesh.chunks[chunk];
            const auto *element = c.Find(core::model::Usage::BlendIndices);
            if (!element)
                return 0;
            const auto values = core::model::Shorts(c, *element);
            if (values.size() != c.vertexCount)
                return 0;
            std::memcpy(out, values.data(), values.size() * sizeof(values[0]));
            return 1;
        });
    }

    int dl_mesh_chunk_indices(const dl_mesh *mesh, uint32_t chunk, uint32_t *out)
    {
        return Guard([&]() -> int {
            if (chunk >= mesh->mesh.chunks.size())
                return 0;
            const auto indices = core::model::Indices(mesh->mesh.chunks[chunk]);
            if (indices.size() != mesh->mesh.chunks[chunk].indexCount)
            {
                Fail("the chunk's indices stop short");
                return 0;
            }
            std::memcpy(out, indices.data(), indices.size() * sizeof(indices[0]));
            return 1;
        });
    }

    // -- Model hierarchies

    dl_model *dl_model_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_model * {
            auto out = std::make_unique<dl_model>();
            if (!out->parsed.Parse(data, len, "model hierarchy"))
                return nullptr;
            auto hierarchy = core::model::HierarchyOf(*out->parsed.file);
            if (!hierarchy)
            {
                Fail("not a model hierarchy");
                return nullptr;
            }
            out->hierarchy = std::move(*hierarchy);
            out->name = Utf8(out->hierarchy.name);
            out->meshFile = Utf8(out->hierarchy.meshFile);
            for (const auto &node : out->hierarchy.nodes)
            {
                dl_model::NodeText text{Utf8(node.name), node.kind, {}, {}, {}};
                if (node.mesh)
                {
                    text.chunk = Utf8(node.mesh->chunk);
                    text.material = Utf8(node.mesh->material);
                    text.part = Utf8(node.mesh->part);
                }
                else if (node.trail)
                {
                    text.material = Utf8(node.trail->material);
                }
                else if (node.cloth)
                {
                    text.material = Utf8(node.cloth->material);
                }
                out->text.push_back(std::move(text));
            }
            return out.release();
        });
    }

    void dl_model_free(dl_model *model)
    {
        delete model;
    }

    const char *dl_model_name(const dl_model *model)
    {
        return model->name.c_str();
    }

    const char *dl_model_mesh_file(const dl_model *model)
    {
        return model->meshFile.c_str();
    }

    uint32_t dl_model_node_count(const dl_model *model)
    {
        return static_cast<uint32_t>(model->hierarchy.nodes.size());
    }

    int dl_model_node(const dl_model *model, uint32_t node, dl_node *out)
    {
        if (node >= model->hierarchy.nodes.size())
            return 0;
        const auto &n = model->hierarchy.nodes[node];
        out->parent = n.parent;
        std::memcpy(out->translation, n.translation.data(), sizeof(out->translation));
        std::memcpy(out->rotation, n.rotation.data(), sizeof(out->rotation));
        out->scale = n.scale.value_or(1.0f);
        out->bone = n.bone.value_or(-1);
        out->has_mesh = n.mesh.has_value() ? 1 : 0;
        out->has_trail = n.trail.has_value() ? 1 : 0;
        out->trail_segment_length = n.trail ? n.trail->segmentLength : 0.0f;
        out->trail_duration = n.trail ? n.trail->duration : 0.0f;
        out->trail_use_variation_tint = n.trail && n.trail->useVariationTint ? 1 : 0;
        out->cut_away = n.mesh && n.mesh->cutAway ? 1 : 0;
        out->casts_shadow = n.mesh && n.mesh->castsRuntimeShadow ? 1 : 0;
        out->use_variation_tint = n.mesh && n.mesh->useVariationTint ? 1 : 0;
        return 1;
    }

    const char *dl_model_node_name(const dl_model *model, uint32_t node)
    {
        return node < model->text.size() ? model->text[node].name.c_str() : "";
    }

    const char *dl_model_node_kind(const dl_model *model, uint32_t node)
    {
        return node < model->text.size() ? model->text[node].kind.c_str() : "";
    }

    const char *dl_model_node_chunk(const dl_model *model, uint32_t node)
    {
        return node < model->text.size() ? model->text[node].chunk.c_str() : "";
    }

    const char *dl_model_node_material(const dl_model *model, uint32_t node)
    {
        return node < model->text.size() ? model->text[node].material.c_str() : "";
    }

    const char *dl_model_node_part(const dl_model *model, uint32_t node)
    {
        return node < model->text.size() ? model->text[node].part.c_str() : "";
    }

    int dl_model_node_cloth(const dl_model *model, uint32_t node, dl_cloth *out)
    {
        if (node >= model->hierarchy.nodes.size())
            return 0;
        const auto &cloth = model->hierarchy.nodes[node].cloth;
        if (!cloth || !cloth->rest)
            return 0;
        out->thickness = cloth->thickness;
        out->density = cloth->density;
        out->bending_stiffness = cloth->bendingStiffness;
        out->stretching_stiffness = cloth->stretchingStiffness;
        out->damping = cloth->dampingCoefficient;
        out->friction = cloth->friction;
        out->pressure = cloth->pressure;
        out->tear_factor = cloth->tearFactor;
        out->collision_response = cloth->collisionResponseCoefficient;
        out->attachment_response = cloth->attachmentResponseCoefficient;
        out->attachment_tear_factor = cloth->attachmentTearFactor;
        out->solver_iterations = cloth->solverIterations;
        std::memcpy(out->external_acceleration, cloth->externalAcceleration.data(), sizeof(out->external_acceleration));
        out->wake_up_counter = cloth->wakeUpCounter;
        out->sleep_linear_velocity = cloth->sleepLinearVelocity;
        const auto &f = cloth->flags;
        const bool bits[14] = {f.pressure,       f.isStatic,        f.disableCollision, f.selfCollision,
                               f.visualization,  f.gravity,         f.bending,          f.bendingOrtho,
                               f.damping,        f.collisionTwoWay, f.triangleCollision, f.tearable,
                               f.hardware,       f.comDamping};
        out->flags = 0;
        for (int i = 0; i < 14; ++i)
            out->flags |= bits[i] ? (1u << i) : 0u;
        out->vertex_count = cloth->rest->vertexCount;
        out->index_count = cloth->rest->indexCount;
        out->attachment_count = static_cast<uint32_t>(cloth->attachments.size());
        return 1;
    }

    int dl_model_node_cloth_rest(const dl_model *model, uint32_t node, float *positions, float *uvs, uint32_t *indices)
    {
        return Guard([&]() -> int {
            if (node >= model->hierarchy.nodes.size())
                return 0;
            const auto &cloth = model->hierarchy.nodes[node].cloth;
            if (!cloth || !cloth->rest)
                return 0;
            const auto &c = *cloth->rest;
            const auto *place = c.Find(core::model::Usage::Position, 0);
            const auto *coord = c.Find(core::model::Usage::TexCoord, 0);
            if (!place)
                return 0;
            const auto where = core::model::Floats(c, *place);
            const auto tex = coord ? core::model::Floats(c, *coord) : decltype(where){};
            const auto index = core::model::Indices(c);
            if (where.size() != c.vertexCount || index.size() != c.indexCount)
                return 0;
            for (std::size_t i = 0; i < where.size(); ++i)
            {
                for (int k = 0; k < 3; ++k)
                    positions[i * 3 + k] = where[i][k];
                uvs[i * 2] = i < tex.size() ? tex[i][0] : 0.0F;
                uvs[i * 2 + 1] = i < tex.size() ? tex[i][1] : 0.0F;
            }
            std::memcpy(indices, index.data(), index.size() * sizeof(index[0]));
            return 1;
        });
    }

    int dl_model_node_cloth_attachment(const dl_model *model, uint32_t node, uint32_t at, uint32_t out[3])
    {
        if (node >= model->hierarchy.nodes.size())
            return 0;
        const auto &cloth = model->hierarchy.nodes[node].cloth;
        if (!cloth || at >= cloth->attachments.size())
            return 0;
        out[0] = cloth->attachments[at].type;
        out[1] = cloth->attachments[at].vertex;
        out[2] = cloth->attachments[at].twoWay ? 1 : 0;
        return 1;
    }

    int dl_model_node_cloth_attachment_whole(const dl_model *model, uint32_t node, uint32_t at,
                                             dl_cloth_attachment *out)
    {
        if (node >= model->hierarchy.nodes.size())
            return 0;
        const auto &cloth = model->hierarchy.nodes[node].cloth;
        if (!cloth || at >= cloth->attachments.size())
            return 0;
        const auto &a = cloth->attachments[at];
        *out = {};
        out->type = a.type;
        out->vertex = a.vertex;
        out->two_way = a.twoWay ? 1 : 0;
        out->tearable = a.tearable ? 1 : 0;
        out->has_local_position = a.localPosition ? 1 : 0;
        if (a.localPosition)
            std::memcpy(out->local_position, a.localPosition->data(), sizeof(out->local_position));
        return 1;
    }

    uint32_t dl_model_node_cloth_attachment_shape(const dl_model *model, uint32_t node, uint32_t at, char *out,
                                                  uint32_t capacity)
    {
        return Guard([&]() -> uint32_t {
            if (capacity != 0)
                out[0] = '\0';
            if (node >= model->hierarchy.nodes.size())
                return 0;
            const auto &cloth = model->hierarchy.nodes[node].cloth;
            if (!cloth || at >= cloth->attachments.size())
                return 0;
            const std::string name = Utf8(cloth->attachments[at].shape);
            if (capacity != 0)
            {
                const std::size_t n = std::min<std::size_t>(name.size(), capacity - 1);
                std::memcpy(out, name.data(), n);
                out[n] = '\0';
            }
            return static_cast<uint32_t>(name.size());
        });
    }

    uint32_t dl_model_node_bones_used(const dl_model *model, uint32_t node, const int32_t **out)
    {
        *out = nullptr;
        if (node >= model->hierarchy.nodes.size() || !model->hierarchy.nodes[node].mesh)
            return 0;
        const auto &bones = model->hierarchy.nodes[node].mesh->bonesUsed;
        *out = bones.data();
        return static_cast<uint32_t>(bones.size());
    }

    uint32_t dl_model_bone_count(const dl_model *model)
    {
        return static_cast<uint32_t>(model->hierarchy.bones.size());
    }

    int32_t dl_model_bone_node(const dl_model *model, uint32_t bone)
    {
        return bone < model->hierarchy.bones.size() ? model->hierarchy.bones[bone] : -1;
    }

    // -- Rooms

    dl_room *dl_room_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_room * {
            auto out = std::make_unique<dl_room>();
            if (!out->parsed.Parse(data, len, "room"))
                return nullptr;
            auto room = core::level::RoomOf(*out->parsed.file);
            if (!room)
            {
                Fail("not a room definition");
                return nullptr;
            }
            out->room = std::move(*room);
            for (const auto &placed : out->room.models)
            {
                out->files.push_back(Utf8(placed.file));
                out->instanceIds.push_back(Utf8(placed.instanceId));
                out->defaultAnimations.push_back(Utf8(placed.defaultAnimation));
                out->blendTrees.push_back(Utf8(placed.blendTree));
                auto &parts = out->parts.emplace_back();
                for (const auto &part : placed.parts)
                    parts.push_back({Utf8(part.part), Utf8(part.atlas)});
                auto &names = out->paramNames.emplace_back();
                for (const auto &param : placed.userParams)
                    names.push_back(Utf8(param.name));
            }
            return out.release();
        });
    }

    void dl_room_free(dl_room *room)
    {
        delete room;
    }

    void dl_room_transform(const dl_room *room, float at[3], float turn[4])
    {
        std::memcpy(at, room->room.at.data(), sizeof(float) * 3);
        std::memcpy(turn, room->room.turn.data(), sizeof(float) * 4);
    }

    uint32_t dl_room_sees(const dl_room *room, const uint32_t **out)
    {
        *out = room->room.sees.data();
        return static_cast<uint32_t>(room->room.sees.size());
    }

    uint32_t dl_room_connects(const dl_room *room, const uint32_t **out)
    {
        *out = room->room.connects.data();
        return static_cast<uint32_t>(room->room.connects.size());
    }

    uint32_t dl_room_light_vis(const dl_room *room, const int32_t **out)
    {
        *out = room->room.lightVis.data();
        return static_cast<uint32_t>(room->room.lightVis.size());
    }

    uint32_t dl_room_model_count(const dl_room *room)
    {
        return static_cast<uint32_t>(room->room.models.size());
    }

    int dl_room_model(const dl_room *room, uint32_t model, dl_placed *out)
    {
        if (model >= room->room.models.size())
            return 0;
        const auto &placed = room->room.models[model];
        std::memcpy(out->at, placed.at.data(), sizeof(out->at));
        std::memcpy(out->turn, placed.turn.data(), sizeof(out->turn));
        out->scale = placed.scale;
        out->part_count = static_cast<uint32_t>(placed.parts.size());
        out->cut_away_override = placed.cutAwayOverride;
        return 1;
    }

    uint32_t dl_room_model_param_count(const dl_room *room, uint32_t model)
    {
        return model < room->room.models.size() ? static_cast<uint32_t>(room->room.models[model].userParams.size())
                                                : 0;
    }

    const char *dl_room_model_param(const dl_room *room, uint32_t model, uint32_t param, float value[4])
    {
        if (model >= room->room.models.size() || param >= room->room.models[model].userParams.size())
            return nullptr;
        std::memcpy(value, room->room.models[model].userParams[param].value.data(), 4 * sizeof(float));
        return room->paramNames[model][param].c_str();
    }

    const char *dl_room_model_file(const dl_room *room, uint32_t model)
    {
        return model < room->files.size() ? room->files[model].c_str() : "";
    }

    const char *dl_room_model_instance_id(const dl_room *room, uint32_t model)
    {
        return model < room->instanceIds.size() ? room->instanceIds[model].c_str() : "";
    }

    const char *dl_room_model_default_animation(const dl_room *room, uint32_t model)
    {
        return model < room->defaultAnimations.size() ? room->defaultAnimations[model].c_str() : "";
    }

    const char *dl_room_model_blend_tree(const dl_room *room, uint32_t model)
    {
        return model < room->blendTrees.size() ? room->blendTrees[model].c_str() : "";
    }

    dl_room_anim_tree *dl_room_anim_tree_parse(const char *xml, size_t len)
    {
        return Guard([&]() -> dl_room_anim_tree * {
            auto tree = core::anb::RoomTreeOf(std::string_view(xml, len));
            if (!tree)
            {
                Fail("not a room animation tree");
                return nullptr;
            }
            auto out = std::make_unique<dl_room_anim_tree>();
            out->tree = std::move(*tree);
            for (const auto &node : out->tree.nodes)
                out->files.push_back(Utf8(node.file));
            return out.release();
        });
    }

    void dl_room_anim_tree_free(dl_room_anim_tree *tree)
    {
        delete tree;
    }

    const char *dl_room_anim_tree_find(const dl_room_anim_tree *tree, const char *node, float *speed, int *no_loop)
    {
        const auto *found = tree->tree.Find(Wide(node));
        if (found == nullptr)
            return nullptr;
        *speed = found->speed;
        *no_loop = found->noLoop ? 1 : 0;
        return tree->files[static_cast<std::size_t>(found - tree->tree.nodes.data())].c_str();
    }

    const char *dl_room_part_name(const dl_room *room, uint32_t model, uint32_t part)
    {
        if (model >= room->parts.size() || part >= room->parts[model].size())
            return "";
        return room->parts[model][part].name.c_str();
    }

    const char *dl_room_part_atlas(const dl_room *room, uint32_t model, uint32_t part)
    {
        if (model >= room->parts.size() || part >= room->parts[model].size())
            return "";
        return room->parts[model][part].atlas.c_str();
    }

    int dl_room_part_offset_scale(const dl_room *room, uint32_t model, uint32_t part, float out[4])
    {
        if (model >= room->room.models.size() || part >= room->room.models[model].parts.size())
            return 0;
        std::memcpy(out, room->room.models[model].parts[part].offsetScale.data(), sizeof(float) * 4);
        return 1;
    }

    uint32_t dl_room_tree_count(const dl_room *room)
    {
        return static_cast<uint32_t>(room->room.trees.size());
    }

    int dl_room_tree(const dl_room *room, uint32_t at, dl_placed_tree *out)
    {
        if (at >= room->room.trees.size())
            return 0;
        const auto &tree = room->room.trees[at];
        std::memcpy(out->at, tree.at.data(), sizeof(out->at));
        std::memcpy(out->turn, tree.turn.data(), sizeof(out->turn));
        out->scale = tree.scale;
        out->tree = tree.tree;
        std::memcpy(out->tint, tree.tint.data(), sizeof(out->tint));
        out->draw_distance = tree.drawDistance;
        return 1;
    }

    // -- Material objects

    dl_mao *dl_mao_parse(const char *text, size_t len)
    {
        return Guard([&]() -> dl_mao * {
            auto mao = core::mao::Read(std::string_view(text, len));
            if (!mao)
            {
                Fail("not a material object");
                return nullptr;
            }
            return new dl_mao{std::move(*mao)};
        });
    }

    void dl_mao_free(dl_mao *mao)
    {
        delete mao;
    }

    const char *dl_mao_material(const dl_mao *mao)
    {
        return mao->mao.material.c_str();
    }

    const char *dl_mao_semantic(const dl_mao *mao)
    {
        return mao->mao.defaultSemantic.c_str();
    }

    uint32_t dl_mao_texture_count(const dl_mao *mao)
    {
        return static_cast<uint32_t>(mao->mao.textures.size());
    }

    const char *dl_mao_texture_slot(const dl_mao *mao, uint32_t at)
    {
        return at < mao->mao.textures.size() ? mao->mao.textures[at].slot.c_str() : "";
    }

    const char *dl_mao_texture_resource(const dl_mao *mao, uint32_t at)
    {
        return at < mao->mao.textures.size() ? mao->mao.textures[at].resource.c_str() : "";
    }

    int dl_mao_texture_requires_id(const dl_mao *mao, uint32_t at)
    {
        return at < mao->mao.textures.size() && mao->mao.textures[at].requiresId ? 1 : 0;
    }

    uint32_t dl_mao_parameter_count(const dl_mao *mao)
    {
        return static_cast<uint32_t>(mao->mao.parameters.size());
    }

    const char *dl_mao_parameter_type(const dl_mao *mao, uint32_t at)
    {
        if (at >= mao->mao.parameters.size())
            return "";
        // The element the parameter was written as; the typed value (core #297) names it.
        switch (mao->mao.parameters[at].value.index())
        {
        case 0:
            return "Float";
        case 1:
            return "Vector4f";
        case 2:
            return "Vector4fArray";
        case 3:
            return "Matrix4x4f";
        default:
            return "SoundType";
        }
    }

    const char *dl_mao_parameter_name(const dl_mao *mao, uint32_t at)
    {
        return at < mao->mao.parameters.size() ? mao->mao.parameters[at].name.c_str() : "";
    }

    // The value as the numbers in file order, separated by spaces.
    const char *dl_mao_parameter_value(const dl_mao *mao, uint32_t at)
    {
        thread_local std::string text;
        text.clear();
        if (at >= mao->mao.parameters.size())
            return "";
        auto put = [&](float v) {
            if (!text.empty())
                text += ' ';
            char buf[40];
            std::snprintf(buf, sizeof buf, "%.9g", v);
            text += buf;
        };
        std::visit(
            [&](const auto &v) {
                using T = std::decay_t<decltype(v)>;
                if constexpr (std::is_same_v<T, float>)
                    put(v);
                else if constexpr (std::is_same_v<T, core::mao::SoundType>)
                    text = std::to_string(v.value);
                else if constexpr (std::is_same_v<T, core::mao::Vector4Array>)
                {
                    for (const auto &g : v)
                        for (float f : g)
                            put(f);
                }
                else
                    for (float f : v)
                        put(f);
            },
            mao->mao.parameters[at].value);
        return text.c_str();
    }

    // -- Pictures

    dl_image *dl_image_decode(const uint8_t *data, size_t len, uint32_t sideMost, int normals)
    {
        return Guard([&]() -> dl_image * {
            auto decoded = core::dds::Decode(std::span(reinterpret_cast<const std::byte *>(data), len), sideMost);
            if (!decoded)
            {
                Fail("not a DDS file this reads");
                return nullptr;
            }
            return new dl_image{normals ? core::dds::Normals(*decoded) : std::move(*decoded)};
        });
    }

    void dl_image_free(dl_image *image)
    {
        delete image;
    }

    uint32_t dl_image_width(const dl_image *image)
    {
        return image->image.width;
    }

    uint32_t dl_image_height(const dl_image *image)
    {
        return image->image.height;
    }

    const uint8_t *dl_image_pixels(const dl_image *image)
    {
        return image->image.rgba.data();
    }

    // -- Room layouts

    dl_stage *dl_stage_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_stage * {
            auto out = std::make_unique<dl_stage>();
            if (!out->parsed.Parse(data, len, "stage"))
                return nullptr;
            auto stage = core::stage::StageOf(*out->parsed.file);
            if (!stage)
            {
                Fail("not a stage");
                return nullptr;
            }
            out->stage = std::move(*stage);
            for (const auto &p : out->stage.places)
            {
                out->placeTags.push_back(Utf8(p.tag));
                out->placeCameras.push_back(Utf8(p.defaultCamera));
            }
            for (const auto &c : out->stage.cameras)
            {
                out->cameraTags.push_back(Utf8(c.tag));
                out->cameraFrom.push_back(Utf8(c.lookingFrom));
                out->cameraAt.push_back(Utf8(c.lookingAtPrimary));
                out->cameraAtSecond.push_back(Utf8(c.lookingAtSecondary));
            }
            return out.release();
        });
    }

    void dl_stage_free(dl_stage *stage)
    {
        delete stage;
    }

    uint32_t dl_stage_place_count(const dl_stage *stage)
    {
        return static_cast<uint32_t>(stage->stage.places.size());
    }

    int dl_stage_place_at(const dl_stage *stage, uint32_t at, dl_stage_place *out)
    {
        if (at >= stage->stage.places.size())
            return 0;
        const auto &p = stage->stage.places[at];
        out->tag = stage->placeTags[at].c_str();
        out->default_camera = stage->placeCameras[at].c_str();
        std::memcpy(out->position, p.position.data(), sizeof(float) * 3);
        std::memcpy(out->orientation, p.orientation.data(), sizeof(float) * 4);
        return 1;
    }

    uint32_t dl_stage_camera_count(const dl_stage *stage)
    {
        return static_cast<uint32_t>(stage->stage.cameras.size());
    }

    int dl_stage_camera_at(const dl_stage *stage, uint32_t at, dl_stage_camera *out)
    {
        if (at >= stage->stage.cameras.size())
            return 0;
        const auto &c = stage->stage.cameras[at];
        out->tag = stage->cameraTags[at].c_str();
        out->looking_from = stage->cameraFrom[at].c_str();
        out->looking_at = stage->cameraAt[at].c_str();
        out->looking_at_second = stage->cameraAtSecond[at].c_str();
        out->looking_at_type = c.lookingAtType;
        out->fov = c.fov;
        std::memcpy(out->position, c.position.data(), sizeof(float) * 3);
        std::memcpy(out->orientation, c.orientation.data(), sizeof(float) * 4);
        return 1;
    }

    dl_layout *dl_layout_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_layout * {
            auto out = std::make_unique<dl_layout>();
            if (!out->parsed.Parse(data, len, "room layout"))
                return nullptr;
            out->layout = core::level::LayoutOf(*out->parsed.file);
            for (const auto &lamp : out->layout.lamps)
                out->lampNames.push_back(Utf8(lamp.name));
            for (const auto &probe : out->layout.probes)
                out->probeCubes.push_back(Utf8(probe.cube));
            return out.release();
        });
    }

    void dl_layout_free(dl_layout *layout)
    {
        delete layout;
    }

    uint32_t dl_layout_lamp_count(const dl_layout *layout)
    {
        return static_cast<uint32_t>(layout->layout.lamps.size());
    }

    int dl_layout_lamp(const dl_layout *layout, uint32_t at, dl_lamp *out)
    {
        if (at >= layout->layout.lamps.size())
            return 0;
        const auto &lamp = layout->layout.lamps[at];
        std::memcpy(out->at, lamp.at.data(), sizeof(out->at));
        std::memcpy(out->colour, lamp.colour.data(), sizeof(out->colour));
        out->radius = lamp.radius;
        out->variation = lamp.variation;
        out->period = lamp.period;
        out->period_delta = lamp.periodDelta;
        out->is_static = lamp.isStatic ? 1 : 0;
        out->affect_domain = lamp.affectDomain;
        out->can_be_occluded = lamp.canBeOccluded ? 1 : 0;
        out->version = lamp.version;
        return 1;
    }

    const char *dl_layout_lamp_name(const dl_layout *layout, uint32_t at)
    {
        return at < layout->lampNames.size() ? layout->lampNames[at].c_str() : "";
    }

    int dl_layout_ambient(const dl_layout *layout, float colour[3])
    {
        if (!layout->layout.ambient)
            return 0;
        std::memcpy(colour, layout->layout.ambient->colour.data(), sizeof(float) * 3);
        return 1;
    }

    uint32_t dl_layout_probe_count(const dl_layout *layout)
    {
        return static_cast<uint32_t>(layout->layout.probes.size());
    }

    int dl_layout_probe(const dl_layout *layout, uint32_t at, dl_probe *out)
    {
        if (at >= layout->layout.probes.size())
            return 0;
        const auto &probe = layout->layout.probes[at];
        std::memcpy(out->at, probe.at.data(), sizeof(out->at));
        std::memcpy(out->irradiance, probe.irradiance.data(), sizeof(out->irradiance));
        return 1;
    }

    const char *dl_layout_probe_cube(const dl_layout *layout, uint32_t at)
    {
        return at < layout->probeCubes.size() ? layout->probeCubes[at].c_str() : "";
    }

    // -- Material definitions

    dl_materials *dl_materials_open(const char *game)
    {
        return Guard([&]() -> dl_materials * {
            const auto path = PathOf(game) / "packages" / "core" / "data" / "materials.erf";
            auto archive = core::erf::Archive::Open(path);
            if (!archive || !archive->Readable())
            {
                Fail("no readable materials.erf at " + path.string());
                return nullptr;
            }
            auto *made = new dl_materials{std::move(*archive)};
            // The renderer's program: dadefaultsub, in subqueuefiles.erf (DAOLib dev/EFFECTS.md, "The draw order").
            std::optional<std::string> text;
            if (auto queues = core::erf::Archive::Open(PathOf(game) / "packages" / "core" / "data" / "subqueuefiles.erf");
                queues && queues->Readable())
                if (const auto bytes = queues->Read(L"dadefaultsub.sub.xml"))
                    text = std::string(reinterpret_cast<const char *>(bytes->data()), bytes->size());
            if (auto states = core::erf::Archive::Open(PathOf(game) / "packages" / "core" / "data" / "states.erf");
                states && states->Readable())
                made->states = std::move(*states);
            if (auto shaders = core::erf::Archive::Open(PathOf(game) / "packages" / "core" / "data" / "shaders.erf");
                shaders && shaders->Readable())
                made->shaders = std::move(*shaders);
            made->program = core::sub::ReadOrFallback(text ? std::optional<std::string_view>(*text) : std::nullopt).program;
            return made;
        });
    }

    void dl_materials_free(dl_materials *materials)
    {
        delete materials;
    }

    // A definition by the name an object gives ("Static.mat"; the archive keeps "static.mat.xml"), read once; nullptr
    // where the archive has none or the text has no Material.
    static const auto DefinitionOf = [](const dl_materials *materials, const std::string &name) -> const core::mat::Definition *
    {
        std::string key = name;
        std::ranges::transform(key, key.begin(), [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
        std::lock_guard guard(materials->lock);
        auto found = materials->definitions.find(key);
        if (found == materials->definitions.end())
        {
            std::optional<core::mat::Definition> read;
            const std::string file = name + ".xml";
            if (const auto bytes = materials->archive.Read(std::wstring(file.begin(), file.end())))
                read = core::mat::Read(std::string_view(reinterpret_cast<const char *>(bytes->data()), bytes->size()));
            found = materials->definitions.emplace(key, std::move(read)).first;
        }
        return found->second ? &*found->second : nullptr;
    };

    // A state file read by the name a pass gives ("Clouds.sta"), as the loader does (0x004FC720): FileNameFor.
    static const auto ReadState = [](const dl_materials *materials, const std::string &name) -> const core::sta::State *
    {
        if (!materials->states)
            return nullptr;
        const std::string file = core::sta::FileNameFor(name);
        std::string key = file;
        std::ranges::transform(key, key.begin(), [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
        std::lock_guard guard(materials->lock);
        auto found = materials->stateFiles.find(key);
        if (found == materials->stateFiles.end())
        {
            std::optional<core::sta::State> read;
            if (const auto bytes = materials->states->Read(std::wstring(file.begin(), file.end())))
                read = core::sta::Read(std::string_view(reinterpret_cast<const char *>(bytes->data()), bytes->size()));
            found = materials->stateFiles.emplace(key, std::move(read)).first;
        }
        return found->second ? &*found->second : nullptr;
    };

    // The constant table of a shader a pass names ("Static1.psh"), read from its compiled file in shaders.erf by the name
    // the loader gives it (the name and ".fxo", as LoadsOf below); nullptr where there is none or it has no table.
    static const auto ShaderTable = [](const dl_materials *materials, const std::string &shader) -> const core::ctab::Table *
    {
        if (!materials->shaders || shader.empty())
            return nullptr;
        std::string file = shader + ".fxo";
        if (file.size() > 0x20 || !core::sta::ValidResourceName(file))
            return nullptr;
        std::ranges::transform(file, file.begin(), [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
        std::lock_guard guard(materials->lock);
        auto found = materials->shaderTables.find(file);
        if (found == materials->shaderTables.end())
        {
            std::optional<core::ctab::Table> read;
            if (const auto bytes = materials->shaders->Read(std::wstring(file.begin(), file.end())))
                read = core::ctab::Read(std::span<const std::byte>(*bytes));
            found = materials->shaderTables.emplace(file, std::move(read)).first;
        }
        return found->second ? &*found->second : nullptr;
    };

    // The sampler register a shader binds a texture to by its sampler's name ("smpDecal"), matched with case as the
    // shader's constant table is searched (core's sta::TextureUnits); nothing where the shader has no such sampler.
    static const auto SamplerUnits = [](const core::ctab::Table *table) -> core::sta::TextureUnits
    {
        return [table](std::string_view name) -> std::optional<int> {
            if (!table)
                return std::nullopt;
            for (const auto &constant : table->constants)
                if (constant.set == core::ctab::RegisterSet::Sampler && constant.name == name)
                    return static_cast<int>(constant.index);
            return std::nullopt;
        };
    };

    int dl_materials_has_definition(const dl_materials *materials, const char *definition)
    {
        return Guard([&]() -> int { return DefinitionOf(materials, definition) ? 1 : 0; });
    }

    // The definition the engine draws a material name with (MaterialManager::GetMaterial 0x004F8370, LoadMaterial
    // 0x004F8150): a name whose ".xml" file name is over 32 characters or has a character outside 0-9 a-z A-Z _ - ( ) .
    // is Default_Missing.mat, and so is one that does not load (0x004F845A), unless it is that already.
    static const auto DefinitionOrMissing = [](const dl_materials *materials, const std::string &name) -> const core::mat::Definition *
    {
        const bool valid = name.size() + 4 <= 32 && core::sta::ValidResourceName(name);
        if (valid)
            if (const auto *found = DefinitionOf(materials, name))
                return found;
        return DefinitionOf(materials, "Default_Missing.mat");
    };

    int dl_materials_state(const dl_materials *materials, const char *name, uint32_t *device, uint8_t *device_set,
                           uint32_t *sampler, uint8_t *sampler_set)
    {
        return Guard([&]() -> int {
            const auto defaults = ReadState(materials, "DefaultState.sta");
            const auto pass = ReadState(materials, name);
            if (!defaults || !pass)
                return 0;
            const auto values = core::sta::Effective(*defaults, *pass);
            for (std::size_t i = 0; i < core::sta::kDeviceStates; ++i)
            {
                device_set[i] = values.device[i].has_value();
                device[i] = values.device[i].value_or(0);
            }
            for (std::size_t stage = 0; stage < core::sta::kSamplerStages; ++stage)
                for (std::size_t type = 0; type < core::sta::kSamplerTypes; ++type)
                {
                    const auto &v = values.sampler[stage][type];
                    sampler_set[stage * core::sta::kSamplerTypes + type] = v.has_value();
                    sampler[stage * core::sta::kSamplerTypes + type] = v.value_or(0);
                }
            return 1;
        });
    }

    uint32_t dl_materials_group_count(const dl_materials *materials)
    {
        return static_cast<uint32_t>(materials->program.groups.size());
    }

    const char *dl_materials_group_id(const dl_materials *materials, uint32_t at)
    {
        return at < materials->program.groups.size() ? materials->program.groups[at].id.c_str() : "";
    }

    int dl_materials_draw_group(const dl_materials *materials, const char *definition, const char *semantic)
    {
        return Guard([&]() -> int {
            const auto *def = DefinitionOrMissing(materials, definition);
            if (!def)
                return -1;
            // The semantic the object is drawn with, as dl_materials_pass_at takes it.
            const core::mat::Semantic *chosen = semantic && *semantic ? def->SemanticNamed(semantic) : nullptr;
            if (!chosen)
                chosen = def->DefaultSemantic();
            if (!chosen)
                return -1;
            // The node the program classifies: the semantic's RenderClass (a list of categories, split on commas and
            // spaces as ParseMaterialCategories does, 0x004F6B40), the material's and the semantic's names.
            core::sub::Node node;
            node.material = definition;
            node.semantic = chosen->name;
            for (const auto &s : def->semantics)
                node.semantics.push_back(s.name);
            std::string token;
            auto flush = [&] {
                if (!token.empty())
                    if (const auto mask = core::sub::CategoryMask(token))
                        node.categories |= *mask;
                token.clear();
            };
            for (char c : chosen->renderClass)
                if (c == ',' || c == ' ')
                    flush();
                else
                    token += c;
            flush();
            const auto placed = materials->program.Classify(node);
            return placed.empty() ? -1 : static_cast<int>(placed.back().group);
        });
    }

    void dl_materials_set_detail(dl_materials *materials, int detail)
    {
        materials->detail = std::clamp(detail, 0, 3);
    }

    int dl_materials_detail(const dl_materials *materials)
    {
        return materials->detail;
    }

    dl_pass *dl_materials_pass(const dl_materials *materials, const char *definition, const char *semantic)
    {
        return dl_materials_pass_at(materials, definition, semantic, 0);
    }

    // What a parameter a material object leaves out holds (ApplyParamDefaults 0x005028C0, dev/MATERIALS.md "What an
    // unset parameter holds"): a Float its Default, else 0; a Vector4f its Default's group when it has one, else
    // zeros; a Vector4fArray the Default's groups cut to the Size, else zeros; a Matrix4x4f its Default, else the
    // identity; a texture its Default's name, else nothing. Empty for an internal parameter, which the engine fills.
    static const auto UnsetValue = [](const core::mat::Parameter &p) -> std::string
    {
        std::string text;
        auto put = [&](float v) {
            if (!text.empty())
                text += ' ';
            char buf[40];
            std::snprintf(buf, sizeof buf, "%.9g", v);
            text += buf;
        };
        if (p.internal)
            return text;
        switch (p.KindOf())
        {
        case core::mat::Kind::Texture:
            return p.defaultValue.value_or("");
        case core::mat::Kind::Float:
            put(p.FloatValue());
            break;
        case core::mat::Kind::Vector4:
            for (float f : p.Vector4Value())
                put(f);
            break;
        case core::mat::Kind::Vector4Array:
            for (const auto &g : p.Vector4ArrayValue())
                for (float f : g)
                    put(f);
            break;
        case core::mat::Kind::Matrix:
            for (float f : p.MatrixValue())
                put(f);
            break;
        default:
            break;
        }
        return text;
    };

    // Whether a technique's passes load, as MaterialTechnique::ValidatePasses (0x00506E40) asks: each pass's slot 2 (Load,
    // 0x00506520) needs LoadVertexShader (0x00506110) and LoadPixelShader (0x00506200) to succeed. A shader is a resource
    // found by its name and ".fxo" (MaterialShaderManager::LoadVertexShader 0x004FE3D0 and LoadPixelShader 0x004FE240
    // append the extension, 0x00AF410C is the exe's ".fxo"; a name over 0x20 characters or not a valid resource name
    // finds nothing), and then compiled on the device (FrameBufferResource::IsValid 0x0045F1C0), which every shipped
    // shader does: the caller answers the first. A pass with an Effect runs its effect's stages and has no shader.
    static const auto LoadsOf = [](dl_resource_exists exists, void *user) -> core::mat::TechniqueLoads
    {
        if (!exists)
            return {};
        return [exists, user](const core::mat::Technique &technique) {
            auto found = [&](const std::string &shader) {
                if (shader.empty())
                    return false;
                std::string resource = shader + ".fxo";
                if (resource.size() > 0x20 || !core::sta::ValidResourceName(resource))
                    return false;
                std::ranges::transform(resource, resource.begin(),
                                       [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
                return exists(user, resource.c_str()) != 0;
            };
            for (const auto &pass : technique.passes)
                if (pass.effect.empty() && !(found(pass.vertexShader) && found(pass.pixelShader)))
                    return false;
            return true;
        };
    };

    int dl_materials_valid(const dl_materials *materials, const char *definition, dl_resource_exists exists, void *user)
    {
        return Guard([&]() -> int {
            const auto *def = DefinitionOrMissing(materials, definition);
            return def && core::mat::Valid(*def, materials->detail, true, LoadsOf(exists, user)) ? 1 : 0;
        });
    }

    struct dl_semantics
    {
        struct Item
        {
            std::string name, technique;
            bool valid = false;
        };
        std::vector<Item> items;
    };

    dl_semantics *dl_materials_semantics(const dl_materials *materials, const char *definition,
                                         dl_resource_exists exists, void *user)
    {
        return Guard([&]() -> dl_semantics * {
            const auto *def = DefinitionOrMissing(materials, definition);
            if (!def)
            {
                Fail(std::string("no definition ") + definition);
                return nullptr;
            }
            auto out = std::make_unique<dl_semantics>();
            for (const auto &s : core::mat::Semantics(*def, materials->detail, true, LoadsOf(exists, user)))
                out->items.push_back({s.semantic->name, s.technique ? s.technique->name : "", s.valid});
            return out.release();
        });
    }

    void dl_semantics_free(dl_semantics *semantics)
    {
        delete semantics;
    }

    uint32_t dl_semantics_count(const dl_semantics *semantics)
    {
        return static_cast<uint32_t>(semantics->items.size());
    }

    const char *dl_semantics_name(const dl_semantics *semantics, uint32_t at)
    {
        return at < semantics->items.size() ? semantics->items[at].name.c_str() : "";
    }

    const char *dl_semantics_technique(const dl_semantics *semantics, uint32_t at)
    {
        return at < semantics->items.size() ? semantics->items[at].technique.c_str() : "";
    }

    int dl_semantics_valid(const dl_semantics *semantics, uint32_t at)
    {
        return at < semantics->items.size() && semantics->items[at].valid ? 1 : 0;
    }

    dl_pass *dl_materials_pass_at(const dl_materials *materials, const char *definition, const char *semantic,
                                  uint32_t index)
    {
        return dl_materials_pass_loaded(materials, definition, semantic, index, nullptr, nullptr);
    }

    dl_pass *dl_materials_pass_loaded(const dl_materials *materials, const char *definition, const char *semantic,
                                      uint32_t index, dl_resource_exists exists, void *user)
    {
        const auto loads = LoadsOf(exists, user);
        return Guard([&]() -> dl_pass * {
            const std::string file = std::string(definition) + ".xml";
            const auto *def = DefinitionOrMissing(materials, definition);
            if (!def)
            {
                Fail("no definition " + file);
                return nullptr;
            }
            // A .mao's DefaultSemantic is taken only where the material has a semantic of that name (FindSemantic,
            // 0x00503140: last to first, without case); otherwise, or where none is named, the material's own default
            // (the one named exactly "Default", else the first: AddSemantic 0x00503520). dev/MATERIALS.md, "Semantics".
            const core::mat::Semantic *chosen = semantic && *semantic ? def->SemanticNamed(semantic) : nullptr;
            const std::string wanted = chosen ? semantic : "";
            if (!chosen)
                chosen = def->DefaultSemantic();
            if (!chosen)
            {
                Fail("no semantic in " + file);
                return nullptr;
            }
            // The technique the engine draws (SelectTechnique, core #298): shader model 3, the graphics detail;
            // nullptr where the engine draws nothing.
            const auto *technique = core::mat::SelectTechnique(*def, wanted, materials->detail, true, loads);
            if (!technique || technique->passes.size() <= index)
            {
                Fail("no technique with pass " + std::to_string(index) + " in " + file + " " + chosen->name);
                return nullptr;
            }
            const auto &pass = technique->passes[index];
            auto out = std::make_unique<dl_pass>();
            out->vertexShader = pass.vertexShader;
            out->pixelShader = pass.pixelShader;
            out->state = pass.state;
            out->renderClass = chosen->renderClass;
            // A Vector4f with a Size over 1 is an array to the engine (GetType 3, 0x0050F0B0): reported as one.
            auto typeOf = [](const core::mat::Parameter &p) -> std::string {
                return !p.internal && p.KindOf() == core::mat::Kind::Vector4Array ? "Vector4fArray" : p.type;
            };
            // The internal parameters of the pass, which the engine fills.
            for (const auto &p : pass.parameters)
                if (p.internal)
                    out->parameters.push_back({p.name, typeOf(p), p.defaultValue.value_or(""), "", true});
            // What an object leaves out holds the first fill of ApplyMaterialDefaults (0x00502BB0): it walks every
            // semantic of the definition from the last, each one's chosen technique, each pass from the last, and
            // ApplyParamDefaults (0x005028C0) fills a name and kind once. So a parameter comes from the last semantic's
            // last pass that has it, whichever pass or semantic the object is drawn with.
            // (core's Defaults is that walk: one parameter of each kind and name, the last semantic's last pass's first.)
            for (const auto *p : core::mat::Defaults(*def, materials->detail, true, loads))
                out->parameters.push_back({p->name, typeOf(*p), p->defaultValue.value_or(""), UnsetValue(*p), false});
            // Each texture's sampler. MaterialPass::ResolveParameters (0x00505150) binds a texture parameter of the pass to
            // a unit of its pixel shader: its Stage where one is written, else the register the shader gives its
            // SamplerName (0x005056A5), and drops it where the shader has none. The pass's state then sets that unit's
            // sampler: the defaults' stage entries with the pass's own over them, an entry naming a sampler placed at the
            // unit the shader gives the name (MaterialState::ApplyState 0x004FBFF0, 0x004FC113-0x004FC19C).
            const auto units = SamplerUnits(ShaderTable(materials, pass.pixelShader));
            const auto *defaults = ReadState(materials, "DefaultState.sta");
            const auto *state = ReadState(materials, pass.state);
            const auto values = defaults && state ? std::optional(core::sta::Effective(*defaults, *state, units))
                                                  : std::nullopt;
            for (auto &param : out->parameters)
            {
                const auto *own = core::mat::Definition::ParameterIn(pass, param.name);
                if (!own || own->KindOf() != core::mat::Kind::Texture)
                    continue;
                const auto unit = own->StageNumber() ? own->StageNumber() : units(own->sampler);
                if (!unit || *unit < 0 || *unit >= static_cast<int>(core::sta::kSamplerStages))
                    continue;
                param.unit = *unit;
                if (!values)
                    continue;
                const auto &stage = values->sampler[static_cast<std::size_t>(*unit)];
                for (std::size_t type = 0; type < core::sta::kSamplerTypes; ++type)
                {
                    param.samplerSet[type] = stage[type].has_value() ? 1 : 0;
                    param.sampler[type] = stage[type].value_or(0);
                }
            }
            return out.release();
        });
    }

    void dl_pass_free(dl_pass *pass)
    {
        delete pass;
    }

    const char *dl_pass_vertex_shader(const dl_pass *pass)
    {
        return pass->vertexShader.c_str();
    }

    const char *dl_pass_pixel_shader(const dl_pass *pass)
    {
        return pass->pixelShader.c_str();
    }

    const char *dl_pass_state(const dl_pass *pass)
    {
        return pass->state.c_str();
    }

    const char *dl_pass_render_class(const dl_pass *pass)
    {
        return pass->renderClass.c_str();
    }

    uint32_t dl_pass_parameter_count(const dl_pass *pass)
    {
        return static_cast<uint32_t>(pass->parameters.size());
    }

    const char *dl_pass_parameter_name(const dl_pass *pass, uint32_t at)
    {
        return at < pass->parameters.size() ? pass->parameters[at].name.c_str() : "";
    }

    const char *dl_pass_parameter_type(const dl_pass *pass, uint32_t at)
    {
        return at < pass->parameters.size() ? pass->parameters[at].type.c_str() : "";
    }

    const char *dl_pass_parameter_default(const dl_pass *pass, uint32_t at)
    {
        return at < pass->parameters.size() ? pass->parameters[at].defaultValue.c_str() : "";
    }

    const char *dl_pass_parameter_unset(const dl_pass *pass, uint32_t at)
    {
        return at < pass->parameters.size() ? pass->parameters[at].unset.c_str() : "";
    }

    int dl_pass_parameter_internal(const dl_pass *pass, uint32_t at)
    {
        return at < pass->parameters.size() && pass->parameters[at].internal ? 1 : 0;
    }

    int dl_pass_parameter_sampler(const dl_pass *pass, uint32_t at, uint32_t *values, uint8_t *set)
    {
        if (at >= pass->parameters.size() || pass->parameters[at].unit < 0)
            return -1;
        const auto &param = pass->parameters[at];
        std::ranges::copy(param.sampler, values);
        std::ranges::copy(param.samplerSet, set);
        return param.unit;
    }

    // -- Level layouts

    uint32_t dl_level_room_count(const dl_level *level)
    {
        return static_cast<uint32_t>(level->layout.rooms.size());
    }

    int dl_level_chunked(const dl_level *level)
    {
        return level->layout.chunks ? 1 : 0;
    }

    int dl_level_cutoff_height(const dl_level *level, int32_t *out)
    {
        if (!level->layout.cutoffHeight)
            return 0;
        *out = *level->layout.cutoffHeight;
        return 1;
    }

    int dl_level_cutoff_enabled(const dl_level *level, int32_t *out)
    {
        if (!level->layout.cutoffEnabled)
            return 0;
        *out = *level->layout.cutoffEnabled ? 1 : 0;
        return 1;
    }

    int32_t dl_level_room_id(const dl_level *level, uint32_t at)
    {
        return at < level->layout.rooms.size() ? level->layout.rooms[at].id : -1;
    }

    const char *dl_level_room_file(const dl_level *level, uint32_t at)
    {
        return at < level->roomFiles.size() ? level->roomFiles[at].c_str() : "";
    }

    dl_level *dl_level_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_level * {
            auto out = std::make_unique<dl_level>();
            if (!out->parsed.Parse(data, len, "level layout"))
                return nullptr;
            auto layout = core::level::LevelLayoutOf(*out->parsed.file);
            if (!layout)
            {
                Fail("not a level layout");
                return nullptr;
            }
            out->layout = std::move(*layout);
            out->skyDome = Utf8(out->layout.skyDome);
            out->globalWind = Utf8(out->layout.globalWind);
            for (const auto &room : out->layout.rooms)
                out->roomFiles.push_back(Utf8(room.file));
            for (const auto &tree : out->layout.trees)
                out->trees.push_back(Utf8(tree));
            for (const auto &effect : out->layout.effects)
            {
                dl_level::Effect e{Utf8(effect.name), {}};
                for (const auto &[name, value] : effect.parameters)
                    e.parameters.emplace_back(Utf8(name), value);
                out->effects.push_back(std::move(e));
            }
            return out.release();
        });
    }

    void dl_level_free(dl_level *level)
    {
        delete level;
    }

    const char *dl_level_sky_dome(const dl_level *level)
    {
        return level->skyDome.c_str();
    }

    void dl_level_sun(const dl_level *level, float direction[3], float colour[4])
    {
        std::memcpy(direction, level->layout.sunDirection.data(), sizeof(float) * 3);
        std::memcpy(colour, level->layout.sunColour.data(), sizeof(float) * 4);
    }

    int dl_level_sun_char(const dl_level *level, float colour[4])
    {
        const auto &c = level->layout.sunColourOnCharacters;
        if (!c)
            return 0;
        std::memcpy(colour, c->data(), sizeof(float) * 4);
        return 1;
    }

    int dl_level_sun_occluded_char(const dl_level *level, int32_t *out)
    {
        if (!level->layout.sunOccludedOnCharacters)
            return 0;
        *out = *level->layout.sunOccludedOnCharacters ? 1 : 0;
        return 1;
    }

    uint32_t dl_level_light_subset_count(const dl_level *level)
    {
        return static_cast<uint32_t>(level->layout.lightSubsets.size());
    }

    uint32_t dl_level_light_subset(const dl_level *level, uint32_t at, const uint32_t **out)
    {
        if (at >= level->layout.lightSubsets.size())
        {
            *out = nullptr;
            return 0;
        }
        const auto &subset = level->layout.lightSubsets[at];
        *out = subset.data();
        return static_cast<uint32_t>(subset.size());
    }

    uint32_t dl_level_effect_count(const dl_level *level)
    {
        return static_cast<uint32_t>(level->effects.size());
    }

    const char *dl_level_effect_name(const dl_level *level, uint32_t effect)
    {
        return effect < level->effects.size() ? level->effects[effect].name.c_str() : "";
    }

    uint32_t dl_level_effect_parameter_count(const dl_level *level, uint32_t effect)
    {
        return effect < level->effects.size() ? static_cast<uint32_t>(level->effects[effect].parameters.size()) : 0;
    }

    const char *dl_level_effect_parameter(const dl_level *level, uint32_t effect, uint32_t at, float *value)
    {
        if (effect >= level->effects.size() || at >= level->effects[effect].parameters.size())
            return "";
        const auto &[name, v] = level->effects[effect].parameters[at];
        *value = v;
        return name.c_str();
    }

    // The atmosphere's values, then the clouds' (CloudDensity, ...): one list, the names differ.
    static const core::level::NamedFloats *AtmosphereValue(const dl_level *level, uint32_t at)
    {
        const auto &sky = level->layout.atmosphere;
        const auto &clouds = level->layout.clouds;
        if (at < sky.size())
            return &sky[at];
        return at - sky.size() < clouds.size() ? &clouds[at - sky.size()] : nullptr;
    }

    uint32_t dl_level_atmosphere_count(const dl_level *level)
    {
        return static_cast<uint32_t>(level->layout.atmosphere.size() + level->layout.clouds.size());
    }

    const char *dl_level_atmosphere_name(const dl_level *level, uint32_t at)
    {
        const core::level::NamedFloats *value = AtmosphereValue(level, at);
        return value ? value->name.c_str() : "";
    }

    uint32_t dl_level_tree_count(const dl_level *level)
    {
        return static_cast<uint32_t>(level->trees.size());
    }

    const char *dl_level_tree(const dl_level *level, uint32_t at)
    {
        return at < level->trees.size() ? level->trees[at].c_str() : "";
    }

    const char *dl_level_wind(const dl_level *level)
    {
        return level->globalWind.c_str();
    }

    int dl_wind_read(const uint8_t *bytes, uint32_t size, float out[9])
    {
        const auto file = core::gff4::File::Parse(std::span<const std::byte>(reinterpret_cast<const std::byte *>(bytes), size));
        const auto wind = file ? core::wind::WindOf(*file) : std::nullopt;
        if (!wind)
            return 0;
        // The values SpeedTreeLibrary::LoadWinds (0x005369C0) hands each CSpeedWind: strength, direction, the gusts'
        // strengths and durations, and the frequency per second (the file's is per minute).
        out[0] = wind->strength;
        std::memcpy(out + 1, wind->direction.data(), sizeof(float) * 3);
        out[4] = wind->gustMinStrength;
        out[5] = wind->gustMaxStrength;
        out[6] = wind->gustFrequency / 60.0F;
        out[7] = wind->gustMinDuration;
        out[8] = wind->gustMaxDuration;
        return 1;
    }

    int dl_wind_cloth_read(const uint8_t *bytes, uint32_t size, float out[17])
    {
        const auto file = core::gff4::File::Parse(std::span<const std::byte>(reinterpret_cast<const std::byte *>(bytes), size));
        const auto wind = file ? core::wind::WindOf(*file) : std::nullopt;
        if (!wind)
            return 0;
        out[0] = wind->clothResponse;
        out[1] = wind->clothResponseLimit;
        out[2] = wind->clothStrength;
        out[3] = wind->clothGustStrengthMin;
        out[4] = wind->clothGustStrengthMax;
        out[5] = wind->clothGustDurationMin;
        out[6] = wind->clothGustDurationMax;
        out[7] = wind->clothGustIntervalMin;
        out[8] = wind->clothGustIntervalMax;
        out[9] = wind->clothGustDirChange;
        std::memcpy(out + 10, wind->clothGustAxisRatio.data(), sizeof(float) * 3);
        out[13] = wind->strength;
        std::memcpy(out + 14, wind->direction.data(), sizeof(float) * 3);
        return 1;
    }

    void dl_level_tree_tint(const dl_level *level, float tint[4])
    {
        std::memcpy(tint, level->layout.treeTint.data(), sizeof(float) * 4);
    }

    uint32_t dl_level_atmosphere_floats(const dl_level *level, uint32_t at, const float **out)
    {
        *out = nullptr;
        const core::level::NamedFloats *value = AtmosphereValue(level, at);
        if (!value)
            return 0;
        *out = value->floats.data();
        return static_cast<uint32_t>(value->floats.size());
    }

    // -- Generic GFF4

    dl_gff4 *dl_gff4_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_gff4 * {
            auto out = std::make_unique<dl_gff4>();
            if (!out->parsed.Parse(data, len, "file"))
                return nullptr;
            return out.release();
        });
    }

    void dl_gff4_free(dl_gff4 *gff)
    {
        delete gff;
    }

    int dl_gff4_int(const dl_gff4 *gff, const uint32_t *path, uint32_t depth, uint32_t label, int64_t *out)
    {
        return Guard([&]() -> int {
            const auto at = gff->At(path, depth);
            if (!at)
                return 0;
            if (auto v = at->Get<std::int32_t>(label))
                *out = *v;
            else if (auto u = at->Get<std::uint32_t>(label))
                *out = *u;
            else if (auto s16 = at->Get<std::int16_t>(label))
                *out = *s16;
            else if (auto u16 = at->Get<std::uint16_t>(label))
                *out = *u16;
            else if (auto u8 = at->Get<std::uint8_t>(label))
                *out = *u8;
            else if (auto s8 = at->Get<std::int8_t>(label))
                *out = *s8;
            else if (auto s64 = at->Get<std::int64_t>(label))
                *out = *s64;
            else
                return 0;
            return 1;
        });
    }

    uint32_t dl_gff4_floats(const dl_gff4 *gff, const uint32_t *path, uint32_t depth, uint32_t label, float *out,
                            uint32_t most)
    {
        return Guard([&]() -> uint32_t {
            const auto at = gff->At(path, depth);
            if (!at)
                return 0;
            const auto floats = at->Floats(label);
            std::memcpy(out, floats.data(), std::min<std::size_t>(floats.size(), most) * sizeof(float));
            return static_cast<uint32_t>(floats.size());
        });
    }

    int dl_gff4_list_bytes(const dl_gff4 *gff, const uint32_t *path, uint32_t depth, uint32_t label, uint16_t element,
                           const uint8_t **out, size_t *len)
    {
        return Guard([&]() -> int {
            const auto at = gff->At(path, depth);
            if (!at)
                return 0;
            const auto bytes = at->ListBytes(label, static_cast<core::gff4::Type>(element));
            if (bytes.empty())
                return 0;
            *out = reinterpret_cast<const uint8_t *>(bytes.data());
            *len = bytes.size();
            return 1;
        });
    }

    // -- Generic GFF4, struct by struct (a save is walked this way)


    int dl_gff4_root(const dl_gff4 *gff, dl_g4s *out)
    {
        return Guard([&]() -> int {
            const auto root = gff->parsed.file->Root();
            if (!root)
                return 0;
            *out = HandleOf(gff, *root);
            return 1;
        });
    }

    int dl_g4s_child(const dl_g4s *s, uint32_t label, dl_g4s *out)
    {
        return Guard([&]() -> int {
            const auto child = StructOf(*s).Child(label);
            if (!child)
                return 0;
            *out = HandleOf(s->gff, *child);
            return 1;
        });
    }

    uint32_t dl_g4s_list(const dl_g4s *s, uint32_t label, dl_g4s *out, uint32_t most)
    {
        return Guard([&]() -> uint32_t {
            const auto list = StructOf(*s).Structs(label);
            for (uint32_t i = 0; out && i < most && i < list.size(); ++i)
                out[i] = HandleOf(s->gff, list[i]);
            return static_cast<uint32_t>(list.size());
        });
    }

    int dl_g4s_label(const dl_g4s *s, char *out, size_t capacity)
    {
        return Guard([&]() -> int {
            const auto &label = StructOf(*s).Label();
            if (label.size() + 1 > capacity)
                return 0;
            std::memcpy(out, label.c_str(), label.size() + 1);
            return 1;
        });
    }

    int dl_g4s_int(const dl_g4s *s, uint32_t label, int64_t *out)
    {
        return Guard([&]() -> int {
            const auto at = StructOf(*s);
            if (auto v = at.Get<std::int32_t>(label))
                *out = *v;
            else if (auto u = at.Get<std::uint32_t>(label))
                *out = *u;
            else if (auto s16 = at.Get<std::int16_t>(label))
                *out = *s16;
            else if (auto u16 = at.Get<std::uint16_t>(label))
                *out = *u16;
            else if (auto u8 = at.Get<std::uint8_t>(label))
                *out = *u8;
            else if (auto s8 = at.Get<std::int8_t>(label))
                *out = *s8;
            else if (auto s64 = at.Get<std::int64_t>(label))
                *out = *s64;
            else if (auto u64 = at.Get<std::uint64_t>(label))
                *out = static_cast<int64_t>(*u64);
            else
                return 0;
            return 1;
        });
    }

    uint32_t dl_g4s_floats(const dl_g4s *s, uint32_t label, float *out, uint32_t most)
    {
        return Guard([&]() -> uint32_t {
            const auto floats = StructOf(*s).Floats(label);
            std::memcpy(out, floats.data(), std::min<std::size_t>(floats.size(), most) * sizeof(float));
            return static_cast<uint32_t>(floats.size());
        });
    }

    int dl_g4s_string(const dl_g4s *s, uint32_t label, char *out, size_t capacity, size_t *needed)
    {
        return Guard([&]() -> int {
            const auto text = StructOf(*s).String(label);
            if (!text)
                return 0;
            const std::string utf8 = Utf8(*text);
            *needed = utf8.size();
            if (out && capacity > utf8.size())
                std::memcpy(out, utf8.c_str(), utf8.size() + 1);
            return 1;
        });
    }

    int dl_g4s_strings(const dl_g4s *s, uint32_t label, char *out, size_t capacity, size_t *needed)
    {
        return Guard([&]() -> int {
            std::string joined;
            for (const auto &one : StructOf(*s).Strings(label))
            {
                joined += Utf8(one);
                joined.push_back('\0');
            }
            *needed = joined.size();
            if (out && capacity >= joined.size())
                std::memcpy(out, joined.data(), joined.size());
            return 1;
        });
    }

    uint32_t dl_g4s_numbers(const dl_g4s *s, uint32_t label, uint32_t *out, uint32_t most)
    {
        return Guard([&]() -> uint32_t {
            const auto list = StructOf(*s).Numbers(label);
            for (uint32_t i = 0; out && i < most && i < list.size(); ++i)
                out[i] = list[i];
            return static_cast<uint32_t>(list.size());
        });
    }

    int dl_g4s_bytes(const dl_g4s *s, uint32_t label, uint16_t element, const uint8_t **out, size_t *len)
    {
        return Guard([&]() -> int {
            const auto bytes = StructOf(*s).ListBytes(label, static_cast<core::gff4::Type>(element));
            if (bytes.empty())
                return 0;
            *out = reinterpret_cast<const uint8_t *>(bytes.data());
            *len = bytes.size();
            return 1;
        });
    }

    int dl_g4s_tlk_text(const dl_g4s *s, uint32_t label, char *out, size_t capacity, size_t *needed)
    {
        return Guard([&]() -> int {
            const auto t = StructOf(*s).Tlk(label);
            const auto &file = *s->gff->parsed.file;
            if (!t || t->text == 0xFFFFFFFFu)
                return 0;
            // The string of its own: a count of UTF-16 units and the units, at an offset in the data.
            const std::size_t p = file.DataOffset() + t->text;
            const auto count = file.U32(p);
            const auto bytes = file.Bytes();
            if (!count || *count == 0 || p + 4 + std::size_t{2} * *count > bytes.size())
                return 0;
            std::wstring text(*count, L'\0');
            for (std::uint32_t i = 0; i < *count; ++i)
            {
                const auto lo = std::to_integer<unsigned>(bytes[p + 4 + std::size_t{2} * i]);
                const auto hi = std::to_integer<unsigned>(bytes[p + 5 + std::size_t{2} * i]);
                text[i] = static_cast<wchar_t>(lo | (hi << 8));
            }
            while (!text.empty() && text.back() == L'\0')
                text.pop_back();
            const std::string utf8 = Utf8(text);
            *needed = utf8.size();
            if (out && capacity > utf8.size())
                std::memcpy(out, utf8.c_str(), utf8.size() + 1);
            return 1;
        });
    }

    int dl_g4s_tlk(const dl_g4s *s, uint32_t label, uint32_t *strref)
    {
        return Guard([&]() -> int {
            const auto t = StructOf(*s).Tlk(label);
            if (!t)
                return 0;
            *strref = t->strref;
            return 1;
        });
    }

    int dl_g4s_has(const dl_g4s *s, uint32_t label)
    {
        return Guard([&]() -> int { return StructOf(*s).Shape().Find(label) != nullptr ? 1 : 0; });
    }

    uint32_t dl_g4s_fields(const dl_g4s *s, uint32_t *labels, uint16_t *types, uint16_t *flags, uint32_t most)
    {
        return Guard([&]() -> uint32_t {
            const auto &fields = StructOf(*s).Shape().fields;
            const std::size_t n = std::min<std::size_t>(fields.size(), most);
            for (std::size_t i = 0; i < n; ++i)
            {
                labels[i] = fields[i].label;
                types[i] = fields[i].type;
                flags[i] = fields[i].flags;
            }
            return static_cast<uint32_t>(fields.size());
        });
    }

    dl_g4e *dl_g4e_new(const dl_gff4 *gff)
    {
        return Guard([&]() -> dl_g4e * { return new dl_g4e{core::gff4::Editor(*gff->parsed.file)}; });
    }

    void dl_g4e_free(dl_g4e *e)
    {
        delete e;
    }

    int dl_g4e_number(dl_g4e *e, const dl_g4s *s, uint32_t label, int64_t value)
    {
        return Guard([&]() -> int { return e->editor.SetNumber(StructOf(*s), label, value) ? 1 : 0; });
    }

    int dl_g4e_floats(dl_g4e *e, const dl_g4s *s, uint32_t label, const float *values, uint32_t count)
    {
        return Guard([&]() -> int {
            return e->editor.SetFloats(StructOf(*s), label, std::span<const float>(values, count)) ? 1 : 0;
        });
    }

    int dl_g4e_string(dl_g4e *e, const dl_g4s *s, uint32_t label, const char *text)
    {
        return Guard([&]() -> int { return e->editor.SetString(StructOf(*s), label, Wide(text)) ? 1 : 0; });
    }

    int dl_g4e_tlk(dl_g4e *e, const dl_g4s *s, uint32_t label, uint32_t strref, const char *text)
    {
        return Guard([&]() -> int {
            const std::wstring own = Wide(text);
            const std::optional<std::wstring_view> given =
                text ? std::optional<std::wstring_view>(own) : std::nullopt;
            return e->editor.SetTlk(StructOf(*s), label, strref, given) ? 1 : 0;
        });
    }

    size_t dl_g4e_bytes(const dl_g4e *e, const uint8_t **out)
    {
        const auto &bytes = e->editor.Bytes();
        *out = reinterpret_cast<const uint8_t *>(bytes.data());
        return bytes.size();
    }

    // -- Area grades

    int dl_area_grade_of(const dl_index *index, int32_t area, dl_area_grade *out)
    {
        return Guard([&]() -> int {
            const auto *copies = index->index->Find("areadata.gda");
            if (!copies || copies->empty())
            {
                Fail("no areadata.gda");
                return 0;
            }
            const auto bytes = index->index->Read(copies->front());
            const auto table = bytes ? core::GdaFile::Parse(*bytes) : std::nullopt;
            if (!table)
            {
                Fail("areadata.gda is no data table");
                return 0;
            }
            const auto id = table->ColumnOf("ID");
            if (!id)
            {
                Fail("areadata.gda has no ID column");
                return 0;
            }
            for (const auto &row : table->Rows())
            {
                const auto *key = std::get_if<std::int64_t>(&row[*id]);
                if (!key || *key != area)
                    continue;
                const auto number = [&](std::string_view column, float fallback) {
                    const auto at = table->ColumnOf(column);
                    if (!at)
                        return fallback;
                    if (const auto *f = std::get_if<double>(&row[*at]))
                        return static_cast<float>(*f);
                    if (const auto *n = std::get_if<std::int64_t>(&row[*at]))
                        return static_cast<float>(*n);
                    return fallback;
                };
                *out = dl_area_grade{};
                if (const auto at = table->ColumnOf("ColorCurves"))
                    if (const auto *name = std::get_if<std::wstring>(&row[*at]))
                    {
                        const auto text = Utf8(*name);
                        std::memcpy(out->curve, text.data(), std::min(text.size(), sizeof(out->curve) - 1));
                    }
                out->brightness = number("HSVBrightness", 1.0f);
                out->contrast = number("HSVContrast", 1.0f);
                out->hue = number("HSVHue", 0.0f);
                out->saturation = number("HSVSaturation", 1.0f);
                return 1;
            }
            Fail("areadata.gda has no row " + std::to_string(area));
            return 0;
        });
    }

    // -- Walk grids

    dl_grid *dl_grid_parse(const uint8_t *arl, size_t len)
    {
        return Guard([&]() -> dl_grid * {
            Parsed parsed;
            if (!parsed.Parse(arl, len, "level layout"))
                return nullptr;
            auto grid = core::navigation::GridOf(*parsed.file);
            if (!grid)
            {
                Fail("the level layout has no walk grid");
                return nullptr;
            }
            return new dl_grid{std::move(*grid)};
        });
    }

    void dl_grid_free(dl_grid *grid)
    {
        delete grid;
    }

    void dl_grid_size(const dl_grid *grid, int32_t *columns, int32_t *rows, float *cellSize, float base[3])
    {
        *columns = grid->grid.columns;
        *rows = grid->grid.rows;
        *cellSize = grid->grid.cellSize;
        std::memcpy(base, grid->grid.base.data(), sizeof(float) * 3);
    }

    float dl_grid_clearance(const dl_grid *grid)
    {
        return grid->grid.clearance;
    }

    float dl_grid_padding(const dl_grid *grid)
    {
        return grid->grid.padding;
    }

    float dl_grid_height_unit(void)
    {
        return core::navigation::kHeightUnit;
    }

    const uint8_t *dl_grid_cells(const dl_grid *grid)
    {
        return grid->grid.cells.data();
    }

    const int16_t *dl_grid_heights(const dl_grid *grid)
    {
        return grid->grid.heights.data();
    }

    const int8_t *dl_grid_sounds(const dl_grid *grid)
    {
        return grid->grid.sounds.data();
    }

    uint32_t dl_grid_light_subsets(const dl_grid *grid, const uint8_t **out)
    {
        *out = grid->grid.lightSubsets.data();
        return static_cast<uint32_t>(grid->grid.lightSubsets.size());
    }

    uint32_t dl_grid_light_subsets16(const dl_grid *grid, const uint16_t **out)
    {
        *out = grid->grid.lightSubsets16.data();
        return static_cast<uint32_t>(grid->grid.lightSubsets16.size());
    }

    const uint8_t *dl_grid_collision(const dl_grid *grid, size_t *len)
    {
        *len = grid->grid.collision.size();
        return grid->grid.collision.data();
    }

    uint32_t dl_grid_level_count(const dl_grid *grid)
    {
        return static_cast<uint32_t>(grid->grid.abstraction.size());
    }

    void dl_grid_level(const dl_grid *grid, uint32_t level, int32_t *blockCells, int32_t *columns, int32_t *rows)
    {
        if (level >= grid->grid.abstraction.size())
            return;
        const auto &l = grid->grid.abstraction[level];
        *blockCells = l.blockCells;
        *columns = l.columns;
        *rows = l.rows;
    }

    uint32_t dl_grid_entrance_count(const dl_grid *grid, uint32_t level, uint32_t block)
    {
        if (level >= grid->grid.abstraction.size() || block >= grid->grid.abstraction[level].blocks.size())
            return 0;
        return static_cast<uint32_t>(grid->grid.abstraction[level].blocks[block].size());
    }

    uint32_t dl_grid_entrance(const dl_grid *grid, uint32_t level, uint32_t block, uint32_t entrance, int32_t *column,
                              int32_t *row)
    {
        if (entrance >= dl_grid_entrance_count(grid, level, block))
            return 0;
        const auto &e = grid->grid.abstraction[level].blocks[block][entrance];
        *column = e.column;
        *row = e.row;
        return static_cast<uint32_t>(e.edges.size());
    }

    int dl_grid_edge(const dl_grid *grid, uint32_t level, uint32_t block, uint32_t entrance, uint32_t edge,
                     uint32_t *toBlock, uint8_t *toEntrance)
    {
        if (entrance >= dl_grid_entrance_count(grid, level, block))
            return 0;
        const auto &e = grid->grid.abstraction[level].blocks[block][entrance];
        if (edge >= e.edges.size())
            return 0;
        *toBlock = e.edges[edge].block;
        *toEntrance = e.edges[edge].entrance;
        return 1;
    }

    int32_t dl_grid_entrance_parent(const dl_grid *grid, uint32_t level, uint32_t block, uint32_t entrance)
    {
        if (entrance >= dl_grid_entrance_count(grid, level, block))
            return -1;
        return grid->grid.abstraction[level].blocks[block][entrance].parent;
    }

    // -- Animation clips

    dl_clip *dl_clip_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_clip * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "animation"))
                return nullptr;
            auto clip = core::clip::ClipOf(*parsed.file);
            if (!clip)
            {
                Fail("not an animation clip");
                return nullptr;
            }
            auto out = std::make_unique<dl_clip>();
            out->clip = std::move(*clip);
            for (const auto &channel : out->clip.channels)
            {
                out->nodes.push_back(Utf8(channel.node));
                out->whats.push_back(Utf8(channel.what));
            }
            return out.release();
        });
    }

    void dl_clip_free(dl_clip *clip)
    {
        delete clip;
    }

    float dl_clip_length(const dl_clip *clip)
    {
        return clip->clip.length;
    }

    int dl_clip_additive(const dl_clip *clip)
    {
        return clip->clip.additive ? 1 : 0;
    }

    int dl_clip_override(const dl_clip *clip)
    {
        return clip->clip.isOverride ? 1 : 0;
    }

    int dl_clip_ignore_scale(const dl_clip *clip)
    {
        return clip->clip.ignoreScale ? 1 : 0;
    }

    uint32_t dl_clip_channel_count(const dl_clip *clip)
    {
        return static_cast<uint32_t>(clip->clip.channels.size());
    }

    const char *dl_clip_channel_node(const dl_clip *clip, uint32_t channel)
    {
        return channel < clip->nodes.size() ? clip->nodes[channel].c_str() : "";
    }

    const char *dl_clip_channel_what(const dl_clip *clip, uint32_t channel)
    {
        return channel < clip->whats.size() ? clip->whats[channel].c_str() : "";
    }

    int dl_clip_channel_is_rotation(const dl_clip *clip, uint32_t channel)
    {
        return channel < clip->clip.channels.size() && clip->clip.channels[channel].IsRotation() ? 1 : 0;
    }

    uint32_t dl_clip_key_count(const dl_clip *clip, uint32_t channel)
    {
        return channel < clip->clip.channels.size() ? static_cast<uint32_t>(clip->clip.channels[channel].keys.size())
                                                    : 0;
    }

    int dl_clip_keys(const dl_clip *clip, uint32_t channel, float *times, float *values)
    {
        if (channel >= clip->clip.channels.size())
            return 0;
        const auto &keys = clip->clip.channels[channel].keys;
        for (std::size_t i = 0; i < keys.size(); ++i)
        {
            times[i] = keys[i].time;
            std::memcpy(values + i * 4, keys[i].value.data(), sizeof(float) * 4);
        }
        return 1;
    }

    // -- A clip's root motion (.gad)

    dl_gad *dl_gad_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_gad * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "root motion"))
                return nullptr;
            auto gad = core::gad::GadOf(*parsed.file);
            if (!gad)
            {
                Fail("not a clip's root motion");
                return nullptr;
            }
            auto out = std::make_unique<dl_gad>();
            out->gad = std::move(*gad);
            out->summary = core::gad::SummaryOf(out->gad);
            return out.release();
        });
    }

    void dl_gad_free(dl_gad *gad)
    {
        delete gad;
    }

    // -- The game's profile

    dl_profile *dl_profile_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_profile * {
            auto bytes = Copied(data, len);
            auto read = core::profile::Read(bytes);
            if (!read)
            {
                Fail("not a profile (PSAV)");
                return nullptr;
            }
            auto out = std::make_unique<dl_profile>();
            out->profile = std::move(*read);
            if (const auto *account = out->profile.Current())
                for (const auto &name : account->unlocked)
                    out->unlocked.push_back(Utf8(name));
            return out.release();
        });
    }

    void dl_profile_free(dl_profile *profile)
    {
        delete profile;
    }

    int dl_profile_has_account(const dl_profile *profile)
    {
        return profile->profile.Current() != nullptr;
    }

    size_t dl_profile_unlocked_count(const dl_profile *profile)
    {
        return profile->unlocked.size();
    }

    const char *dl_profile_unlocked(const dl_profile *profile, size_t index)
    {
        return index < profile->unlocked.size() ? profile->unlocked[index].c_str() : "";
    }

    size_t dl_profile_achievement_count(const dl_profile *profile)
    {
        const auto *account = profile->profile.Current();
        return account ? account->achievements.size() : 0;
    }

    int dl_profile_achievement(const dl_profile *profile, size_t index, int32_t *id, int *is_new, int *online,
                               int32_t *count)
    {
        const auto *account = profile->profile.Current();
        if (!account || index >= account->achievements.size())
            return 0;
        const auto &a = account->achievements[index];
        *id = a.index;
        *is_new = a.isNew;
        *online = a.online;
        *count = a.count;
        return 1;
    }

    dl_ffx *dl_ffx_read(const char *text, size_t len, int cinematics_allowed)
    {
        return Guard([&]() -> dl_ffx * {
            auto out = std::make_unique<dl_ffx>();
            core::ffx::Options options;
            options.cinematicsAllowed = cinematics_allowed != 0;
            out->effects = core::ffx::Read(std::string_view(text, len), options);
            return out.release();
        });
    }

    void dl_ffx_free(dl_ffx *ffx)
    {
        delete ffx;
    }

    uint32_t dl_ffx_effect_count(const dl_ffx *ffx)
    {
        return static_cast<uint32_t>(ffx->effects.size());
    }

    int dl_ffx_effect(const dl_ffx *ffx, uint32_t effect, dl_ffx_effect_info *out)
    {
        if (effect >= ffx->effects.size())
            return 0;
        const auto &e = ffx->effects[effect];
        out->id = e.id.c_str();
        out->layer = e.layer;
        out->min_lod = e.minLod;
        out->cinematics = e.cinematics ? 1 : 0;
        out->available = e.available ? 1 : 0;
        out->resources = static_cast<uint32_t>(e.resources.size());
        out->requirements = static_cast<uint32_t>(e.requirements.size());
        out->stages = static_cast<uint32_t>(e.stages.size());
        return 1;
    }

    int dl_ffx_resource(const dl_ffx *ffx, uint32_t effect, uint32_t at, int32_t *kind, const char **id, int32_t *index,
                        uint32_t *attributes)
    {
        if (effect >= ffx->effects.size() || at >= ffx->effects[effect].resources.size())
            return 0;
        const auto &r = ffx->effects[effect].resources[at];
        *kind = static_cast<int32_t>(r.kind);
        *id = r.id.c_str();
        *index = r.index;
        *attributes = static_cast<uint32_t>(r.attributes.size());
        return 1;
    }

    int dl_ffx_resource_attribute(const dl_ffx *ffx, uint32_t effect, uint32_t resource, uint32_t at, const char **name,
                                  const char **value)
    {
        if (effect >= ffx->effects.size() || resource >= ffx->effects[effect].resources.size() ||
            at >= ffx->effects[effect].resources[resource].attributes.size())
            return 0;
        const auto &a = ffx->effects[effect].resources[resource].attributes[at];
        *name = a.name.c_str();
        *value = a.value.c_str();
        return 1;
    }

    int dl_ffx_requirement(const dl_ffx *ffx, uint32_t effect, uint32_t at, const char **id, const char **effect_id)
    {
        if (effect >= ffx->effects.size() || at >= ffx->effects[effect].requirements.size())
            return 0;
        const auto &r = ffx->effects[effect].requirements[at];
        *id = r.id.c_str();
        *effect_id = r.effectId.c_str();
        return 1;
    }

    int dl_ffx_stage(const dl_ffx *ffx, uint32_t effect, uint32_t at, const char **id, int32_t *event, uint32_t *filters)
    {
        if (effect >= ffx->effects.size() || at >= ffx->effects[effect].stages.size())
            return 0;
        const auto &s = ffx->effects[effect].stages[at];
        *id = s.id.c_str();
        *event = static_cast<int32_t>(s.event);
        *filters = static_cast<uint32_t>(s.filters.size());
        return 1;
    }

    int dl_ffx_filter(const dl_ffx *ffx, uint32_t effect, uint32_t stage, uint32_t at, const char **id,
                      const char **material, uint32_t *instructions)
    {
        if (effect >= ffx->effects.size() || stage >= ffx->effects[effect].stages.size() ||
            at >= ffx->effects[effect].stages[stage].filters.size())
            return 0;
        const auto &f = ffx->effects[effect].stages[stage].filters[at];
        *id = f.id.c_str();
        *material = f.material.c_str();
        *instructions = static_cast<uint32_t>(f.instructions.size());
        return 1;
    }

    int dl_ffx_instruction(const dl_ffx *ffx, uint32_t effect, uint32_t stage, uint32_t filter, uint32_t at,
                           dl_ffx_instruction_info *out)
    {
        if (effect >= ffx->effects.size() || stage >= ffx->effects[effect].stages.size() ||
            filter >= ffx->effects[effect].stages[stage].filters.size() ||
            at >= ffx->effects[effect].stages[stage].filters[filter].instructions.size())
            return 0;
        *out = dl_ffx_instruction_info{};
        out->name = "";
        out->other = "";
        const auto &instruction = ffx->effects[effect].stages[stage].filters[filter].instructions[at];
        out->kind = static_cast<int32_t>(instruction.index());
        std::visit(
            [out](const auto &i) {
                using T = std::decay_t<decltype(i)>;
                if constexpr (std::is_same_v<T, core::ffx::SetResource>)
                {
                    out->name = i.resource.c_str();
                    out->value = i.value;
                }
                else if constexpr (std::is_same_v<T, core::ffx::ParameterFromResource>)
                {
                    out->name = i.parameter.c_str();
                    out->other = i.resource.c_str();
                    out->number = static_cast<int32_t>(i.kind);
                }
                else if constexpr (std::is_same_v<T, core::ffx::TextureFromResource>)
                {
                    out->name = i.parameter.c_str();
                    out->other = i.resource.c_str();
                }
                else if constexpr (std::is_same_v<T, core::ffx::ParameterValue>)
                {
                    out->name = i.parameter.c_str();
                    out->value = i.value;
                }
                else if constexpr (std::is_same_v<T, core::ffx::ParameterSize>)
                {
                    out->name = i.parameter.c_str();
                    out->other = i.target.c_str();
                    out->flag = i.height ? 1 : 0;
                }
                else if constexpr (std::is_same_v<T, core::ffx::Copy>)
                {
                    out->name = i.source.c_str();
                    out->other = i.destination.c_str();
                    out->number = i.filter;
                    out->flag = i.fromBackBuffer ? 1 : 0;
                }
                else if constexpr (std::is_same_v<T, core::ffx::Bind>)
                {
                    out->name = i.resource.c_str();
                    out->number = i.index;
                    out->flag = static_cast<int32_t>(i.subject);
                    out->viewport = static_cast<int32_t>(i.viewport);
                }
                else if constexpr (std::is_same_v<T, core::ffx::Run>)
                {
                    out->name = i.semantic.c_str();
                }
                else if constexpr (std::is_same_v<T, core::ffx::Dump>)
                {
                    out->name = i.target.c_str();
                    out->other = i.path.c_str();
                }
            },
            instruction);
        return 1;
    }

    float dl_gad_length(const dl_gad *gad)
    {
        return gad->summary.length;
    }

    int dl_gad_has_gob_anim(const dl_gad *gad)
    {
        return gad->summary.hasGobAnim ? 1 : 0;
    }

    void dl_gad_travel(const dl_gad *gad, float *xyz)
    {
        std::memcpy(xyz, gad->summary.translation.data(), sizeof(float) * 3);
    }

    float dl_gad_yaw_degrees(const dl_gad *gad)
    {
        return gad->summary.yawDegrees;
    }

    int dl_gad_position_at(const dl_gad *gad, float time, float *xyz)
    {
        auto at = core::gad::PositionAt(gad->gad.translation, time);
        if (!at)
            return 0;
        std::memcpy(xyz, at->data(), sizeof(float) * 3);
        return 1;
    }

    int dl_gad_orientation_at(const dl_gad *gad, float time, float *xyzw)
    {
        auto at = core::gad::OrientationAt(gad->gad.rotation, time);
        if (!at)
            return 0;
        std::memcpy(xyzw, at->data(), sizeof(float) * 4);
        return 1;
    }

    // -- Faces (FaceFX)

    dl_face_set *dl_face_set_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_face_set * {
            auto set = core::facefx::ReadAnimSet(std::as_bytes(std::span(data, len)));
            if (!set)
            {
                Fail("not a FaceFX animation set");
                return nullptr;
            }
            auto out = std::make_unique<dl_face_set>();
            out->set = std::move(*set);
            for (const auto &group : out->set.groups)
                for (const auto &anim : group.anims)
                {
                    out->anims.push_back(&anim);
                    out->names.push_back(anim.name);
                }
            return out.release();
        });
    }

    void dl_face_set_free(dl_face_set *set)
    {
        delete set;
    }

    uint32_t dl_face_set_anim_count(const dl_face_set *set)
    {
        return static_cast<uint32_t>(set->anims.size());
    }

    const char *dl_face_set_anim_name(const dl_face_set *set, uint32_t anim)
    {
        return anim < set->names.size() ? set->names[anim].c_str() : "";
    }

    float dl_face_set_anim_end(const dl_face_set *set, uint32_t anim)
    {
        return anim < set->anims.size() ? set->anims[anim]->EndTime() : 0.0f;
    }

    float dl_face_set_anim_start(const dl_face_set *set, uint32_t anim)
    {
        if (anim >= set->anims.size())
            return 0.0f;
        bool any = false;
        float start = 0.0f;
        for (const auto &c : set->anims[anim]->curves)
        {
            if (!c.keys.empty() && (!any || c.keys.front().time < start))
            {
                start = c.keys.front().time;
                any = true;
            }
        }
        return start;
    }

    dl_face_actor *dl_face_actor_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_face_actor * {
            auto actor = core::facefx::ReadActor(std::as_bytes(std::span(data, len)));
            if (!actor)
            {
                Fail("not a FaceFX actor");
                return nullptr;
            }
            auto out = std::make_unique<dl_face_actor>();
            out->actor = std::move(*actor);
            for (const auto &bone : out->actor.bones)
                out->names.push_back(bone.reference.name);
            return out.release();
        });
    }

    void dl_face_actor_free(dl_face_actor *actor)
    {
        delete actor;
    }

    uint32_t dl_face_actor_bone_count(const dl_face_actor *actor)
    {
        return static_cast<uint32_t>(actor->actor.bones.size());
    }

    const char *dl_face_actor_bone_name(const dl_face_actor *actor, uint32_t bone)
    {
        return bone < actor->names.size() ? actor->names[bone].c_str() : "";
    }

    int dl_face_evaluate(const dl_face_actor *actor, const dl_face_set *set, uint32_t anim, float time,
                         dl_face_bone *bones, float *emotions)
    {
        if (anim >= set->anims.size())
            return 0;
        const auto state = core::facefx::Evaluate(actor->actor, *set->anims[anim], time);
        const auto quaternion = [](const std::array<float, 4> &wxyz, float *out)
        {
            out[0] = wxyz[1];
            out[1] = wxyz[2];
            out[2] = wxyz[3];
            out[3] = wxyz[0];
        };
        for (std::size_t i = 0; i < state.bones.size() && i < actor->actor.bones.size(); ++i)
        {
            const auto &b = state.bones[i];
            std::memcpy(bones[i].position, b.position.data(), sizeof(float) * 3);
            quaternion(b.rotation, bones[i].rotation);
            std::memcpy(bones[i].scale, b.scale.data(), sizeof(float) * 3);
            quaternion(b.rotationDelta, bones[i].rotation_delta);
            std::memcpy(bones[i].node_rotation, b.nodeRotation.data(), sizeof(float) * 4);
            std::memcpy(bones[i].position_delta, b.positionDelta.data(), sizeof(float) * 3);
        }
        std::memcpy(emotions, state.emotionWeights.data(), sizeof(float) * 8);
        return 1;
    }

    // -- Data tables

    int dl_table_number(const dl_index *index, const char *table, int32_t id, const char *column, double *out)
    {
        return Guard([&]() -> int {
            const auto gda = index->index->Table(table);
            if (!gda)
            {
                Fail(std::string("no table ") + table);
                return 0;
            }
            const auto wanted = gda->ColumnOf(column);
            if (!gda->ColumnOf("ID") || !wanted)
            {
                Fail(std::string(table) + " has no ID or no " + column + " column");
                return 0;
            }
            // The row by its ID and the column by its hash, both kept on the table as it is read (DAOLib #274).
            const auto *row = gda->Row(id);
            if (!row)
            {
                Fail(std::string(table) + " has no row " + std::to_string(id));
                return 0;
            }
            if (const auto *f = std::get_if<double>(&(*row)[*wanted]))
                *out = *f;
            else if (const auto *n = std::get_if<std::int64_t>(&(*row)[*wanted]))
                *out = static_cast<double>(*n);
            else
                return 0;
            return 1;
        });
    }

    // -- Templates

    // -- Areas

    dl_area *dl_area_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_area * {
            const auto bytes = Copied(data, len);
            const auto file = core::gff3::File::Parse(bytes);
            if (!file)
            {
                Fail("not a GFF3 file");
                return nullptr;
            }
            auto area = core::area::AreaOf(*file);
            if (!area)
            {
                Fail("not an area");
                return nullptr;
            }
            auto out = std::make_unique<dl_area>();
            out->area = std::move(*area);
            return out.release();
        });
    }

    void dl_area_free(dl_area *area)
    {
        delete area;
    }

    const char *dl_area_tag(const dl_area *area)
    {
        return area->area.tag.c_str();
    }

    const char *dl_area_layout(const dl_area *area)
    {
        return area->area.layout.c_str();
    }

    const char *dl_area_script(const dl_area *area)
    {
        return area->area.script.c_str();
    }

    int dl_area_id(const dl_area *area, int32_t *out)
    {
        const auto id = area->area.AreaId();
        if (!id)
            return 0;
        *out = *id;
        return 1;
    }

    uint32_t dl_area_name(const dl_area *area)
    {
        return area->area.name;
    }

    int32_t dl_area_north(const dl_area *area)
    {
        return area->area.north;
    }

    uint32_t dl_area_count(const dl_area *area, uint32_t kind)
    {
        switch (kind)
        {
        case 0:
            return static_cast<uint32_t>(area->area.creatures.size());
        case 1:
            return static_cast<uint32_t>(area->area.placeables.size());
        case 2:
            return static_cast<uint32_t>(area->area.waypoints.size());
        case 3:
            return static_cast<uint32_t>(area->area.stores.size());
        case 4:
            return static_cast<uint32_t>(area->area.stages.size());
        case 5:
            return static_cast<uint32_t>(area->area.triggers.size());
        default:
            return 0;
        }
    }

    int dl_area_object_at(const dl_area *area, uint32_t kind, uint32_t at, dl_area_object *out)
    {
        const auto *placed = area->Object(kind, at);
        if (!placed)
            return 0;
        std::memcpy(out->at, placed->at.data(), sizeof(out->at));
        std::memcpy(out->turn, placed->turn.data(), sizeof(out->turn));
        // CCObject::CCObject sets +0x2C5 = 1 (0x00699BA4); ReadFields writes it only where Active is found (0x0069AD39).
        out->active = placed->active.value_or(1);
        out->importance = placed->importance;
        return 1;
    }

    const char *dl_area_object_template(const dl_area *area, uint32_t kind, uint32_t at)
    {
        const auto *placed = area->Object(kind, at);
        return placed ? placed->templateResRef.c_str() : "";
    }

    const char *dl_area_object_tag(const dl_area *area, uint32_t kind, uint32_t at)
    {
        const auto *placed = area->Object(kind, at);
        return placed ? placed->tag.c_str() : "";
    }

    uint32_t dl_area_object_var_count(const dl_area *area, uint32_t kind, uint32_t at)
    {
        const auto *vars = area->Vars(kind, at);
        return vars ? static_cast<uint32_t>(vars->size()) : 0;
    }

    const char *dl_area_object_var_name(const dl_area *area, uint32_t kind, uint32_t at, uint32_t var)
    {
        const auto *vars = area->Vars(kind, at);
        return vars && var < vars->size() ? (*vars)[var].name.c_str() : "";
    }

    int dl_area_object_var_int(const dl_area *area, uint32_t kind, uint32_t at, uint32_t var, int64_t *out)
    {
        const auto *vars = area->Vars(kind, at);
        if (!vars || var >= vars->size())
            return 0;
        const auto *value = std::get_if<std::int32_t>(&(*vars)[var].value);
        if (!value)
            return 0;
        *out = *value;
        return 1;
    }

    uint8_t dl_area_object_var_type(const dl_area *area, uint32_t kind, uint32_t at, uint32_t var)
    {
        const auto *vars = area->Vars(kind, at);
        return vars && var < vars->size() ? (*vars)[var].type : 0;
    }

    int dl_area_object_var_float(const dl_area *area, uint32_t kind, uint32_t at, uint32_t var, float *out)
    {
        const auto *vars = area->Vars(kind, at);
        if (!vars || var >= vars->size())
            return 0;
        const auto *value = std::get_if<float>(&(*vars)[var].value);
        if (!value)
            return 0;
        *out = *value;
        return 1;
    }

    const char *dl_area_object_var_text(const dl_area *area, uint32_t kind, uint32_t at, uint32_t var)
    {
        const auto *vars = area->Vars(kind, at);
        if (!vars || var >= vars->size())
            return nullptr;
        const auto *value = std::get_if<std::string>(&(*vars)[var].value);
        return value ? value->c_str() : nullptr;
    }

    int dl_area_trigger(const dl_area *area, uint32_t at, int32_t *kind, const char **script)
    {
        if (at >= area->area.triggers.size())
            return 0;
        const auto &t = area->area.triggers[at];
        *kind = t.type.value_or(-1);
        *script = t.script.c_str();
        return 1;
    }

    uint32_t dl_area_trigger_point_count(const dl_area *area, uint32_t at)
    {
        return at < area->area.triggers.size() ? static_cast<uint32_t>(area->area.triggers[at].geometry.size()) : 0;
    }

    int dl_area_trigger_point(const dl_area *area, uint32_t at, uint32_t point, float out[3])
    {
        if (point >= dl_area_trigger_point_count(area, at))
            return 0;
        const auto &p = area->area.triggers[at].geometry[point];
        out[0] = p[0];
        out[1] = p[1];
        out[2] = p[2];
        return 1;
    }

    int dl_area_placeable_state(const dl_area *area, uint32_t at, int32_t *out)
    {
        if (at >= area->area.placeables.size() || !area->area.placeables[at].initialState)
            return 0;
        *out = *area->area.placeables[at].initialState;
        return 1;
    }

    int dl_area_placeable_rooms(const dl_area *area, uint32_t at, int32_t out[2])
    {
        if (at >= area->area.placeables.size())
            return 0;
        out[0] = area->area.placeables[at].roomId1;
        out[1] = area->area.placeables[at].roomId2;
        return 1;
    }

    int dl_area_waypoint_note(const dl_area *area, uint32_t at, int32_t *has, uint32_t *text, int32_t *type,
                              int32_t *enabled)
    {
        if (at >= area->area.waypoints.size())
            return 0;
        const auto &w = area->area.waypoints[at];
        *has = w.hasMapNote ? 1 : 0;
        *text = w.mapNote;
        *type = w.mapNoteType;
        *enabled = w.mapNoteEnabled ? 1 : 0;
        return 1;
    }

    // Each field core read from the instance (none where it lacks it, DAOLib cc9b742, #263) is marked present, so that
    // one it lacks leaves the template's, as the engine's field reader does (its default the current value, 0x00A37050).
    // Every instance of the install's areas has each of them (paragon-agent-2's survey, 2026-10-25: 5,581 placeables and
    // 6,332 creatures of 238 areas, all as Ints and Floats), so the template's stands only in an area made otherwise.
    int dl_area_object_fields(const dl_area *area, uint32_t kind, uint32_t at, dl_area_instance_fields *out)
    {
        *out = {};
        const auto take = [out](const auto &field, uint32_t bit, auto &to) {
            if (field)
            {
                out->present |= bit;
                to = static_cast<std::remove_reference_t<decltype(to)>>(*field);
            }
        };
        if (kind == 0 && at < area->area.creatures.size())
        {
            const auto &c = area->area.creatures[at];
            take(c.treasureCategory, DL_AREA_FIELD_TREASURE_CATEGORY, out->treasure_category);
            take(c.interactRadius, DL_AREA_FIELD_INTERACT_RADIUS, out->interact_radius);
            take(c.isSelectable, DL_AREA_FIELD_IS_SELECTABLE, out->is_selectable);
            take(c.trackable, DL_AREA_FIELD_TRACKABLE, out->trackable);
            take(c.teamId, DL_AREA_FIELD_TEAM, out->team);
            take(c.rank, DL_AREA_FIELD_RANK, out->rank);
            return 1;
        }
        if (kind == 1 && at < area->area.placeables.size())
        {
            const auto &p = area->area.placeables[at];
            take(p.treasureCategory, DL_AREA_FIELD_TREASURE_CATEGORY, out->treasure_category);
            take(p.interactRadius, DL_AREA_FIELD_INTERACT_RADIUS, out->interact_radius);
            take(p.pickLock, DL_AREA_FIELD_PICK_LOCK, out->pick_lock);
            take(p.trapDetection, DL_AREA_FIELD_TRAP_DETECTION, out->trap_detection);
            take(p.trapDisarm, DL_AREA_FIELD_TRAP_DISARM, out->trap_disarm);
            take(p.teamId, DL_AREA_FIELD_TEAM, out->team);
            take(p.rank, DL_AREA_FIELD_RANK, out->rank);
            take(p.useable, DL_AREA_FIELD_USEABLE, out->useable);
            return 1;
        }
        return 0;
    }

    int dl_area_object_reactions_at(const dl_area *area, uint32_t kind, uint32_t at, dl_area_object_reactions *out)
    {
        *out = {};
        const auto *placed = area->Object(kind, at);
        if (!placed)
            return 0;
        if (placed->lastHostileActor)
        {
            out->present |= DL_AREA_REACTION_LAST_HOSTILE_ACTOR;
            out->last_hostile_actor = *placed->lastHostileActor;
        }
        if (placed->groupOverridden)
        {
            out->present |= DL_AREA_REACTION_GROUP_OVERRIDDEN;
            out->group_overridden = *placed->groupOverridden;
        }
        if (placed->groupForceHostile)
        {
            out->present |= DL_AREA_REACTION_GROUP_FORCE_HOSTILE;
            out->group_force_hostile = *placed->groupForceHostile;
        }
        out->listener_count = static_cast<uint32_t>(placed->eventListeners.size());
        if (placed->isDestroyable)
        {
            out->present |= DL_AREA_REACTION_IS_DESTROYABLE;
            out->is_destroyable = *placed->isDestroyable ? 1 : 0;
        }
        if (placed->plot)
        {
            out->present |= DL_AREA_REACTION_PLOT;
            out->plot = *placed->plot ? 1 : 0;
        }
        if (placed->immortal)
        {
            out->present |= DL_AREA_REACTION_IMMORTAL;
            out->immortal = *placed->immortal;
        }
        if (placed->groupId)
        {
            out->present |= DL_AREA_REACTION_GROUP_ID;
            out->group_id = *placed->groupId;
        }
        if (placed->aiLevel)
        {
            out->present |= DL_AREA_REACTION_AI_LEVEL;
            out->ai_level = *placed->aiLevel;
        }
        out->enabled_event_count = static_cast<uint32_t>(placed->enabledEvents.size());
        out->event_script = placed->eventScript ? placed->eventScript->c_str() : nullptr;
        out->conversation = placed->conversation ? placed->conversation->c_str() : nullptr;
        return 1;
    }

    const int32_t *dl_area_object_enabled_events(const dl_area *area, uint32_t kind, uint32_t at, uint32_t *count)
    {
        *count = 0;
        const auto *placed = area->Object(kind, at);
        if (!placed || placed->enabledEvents.empty())
            return nullptr;
        *count = static_cast<uint32_t>(placed->enabledEvents.size());
        return placed->enabledEvents.data();
    }

    const int32_t *dl_area_object_listener(const dl_area *area, uint32_t kind, uint32_t at, uint32_t index,
                                           int32_t *event_type, uint32_t *count)
    {
        const auto *placed = area->Object(kind, at);
        if (!placed || index >= placed->eventListeners.size())
            return nullptr;
        const auto &l = placed->eventListeners[index];
        *event_type = l.eventType;
        *count = static_cast<uint32_t>(l.objectIds.size());
        return l.objectIds.data();
    }

    int dl_area_creature_weapons_drawn(const dl_area *area, uint32_t at)
    {
        if (at < area->area.creatures.size())
        {
            return area->area.creatures[at].weaponsDrawn.value_or(false) ? 1 : 0;
        }
        return -1;
    }

    dl_gff3 *dl_gff3_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_gff3 * {
            auto out = std::make_unique<dl_gff3>();
            out->bytes = Copied(data, len);
            out->file = core::gff3::File::Parse(out->bytes);
            if (!out->file)
            {
                Fail("not a GFF3 file");
                return nullptr;
            }
            return out.release();
        });
    }

    void dl_gff3_free(dl_gff3 *gff)
    {
        delete gff;
    }

    int dl_gff3_text(const dl_gff3 *gff, const char *path, char *out, size_t capacity)
    {
        return Guard([&]() -> int {
            if (capacity)
                out[0] = '\0';
            const auto at = gff->Find(path);
            if (!at)
                return 0;
            auto text = at->first.ResRef(at->second);
            if (!text)
                text = at->first.String(at->second);
            if (!text || capacity == 0)
                return 0;
            const auto n = std::min(text->size(), capacity - 1);
            std::memcpy(out, text->data(), n);
            out[n] = '\0';
            return 1;
        });
    }

    int dl_gff3_strref(const dl_gff3 *gff, const char *path, uint32_t *out)
    {
        return Guard([&]() -> int {
            const auto at = gff->Find(path);
            if (!at)
                return 0;
            const auto loc = at->first.Loc(at->second);
            if (!loc)
                return 0;
            *out = loc->strref;
            return 1;
        });
    }

    int dl_gff3_int(const dl_gff3 *gff, const char *path, int64_t *out)
    {
        return Guard([&]() -> int {
            const auto at = gff->Find(path);
            if (!at)
                return 0;
            const auto &[s, label] = *at;
            if (auto v = s.Get<std::int32_t>(label))
                *out = *v;
            else if (auto u = s.Get<std::uint32_t>(label))
                *out = *u;
            else if (auto w = s.Get<std::uint16_t>(label))
                *out = *w;
            else if (auto i = s.Get<std::int16_t>(label))
                *out = *i;
            else if (auto b = s.Get<std::uint8_t>(label))
                *out = *b;
            else if (auto c = s.Get<std::int8_t>(label))
                *out = *c;
            else
                return 0;
            return 1;
        });
    }

    uint32_t dl_gff3_count(const dl_gff3 *gff, const char *path)
    {
        return Guard([&]() -> uint32_t {
            const auto at = gff->Find(path);
            return at ? static_cast<uint32_t>(at->first.ListSize(at->second)) : 0;
        });
    }

    int dl_gff3_float(const dl_gff3 *gff, const char *path, double *out)
    {
        return Guard([&]() -> int {
            const auto at = gff->Find(path);
            if (!at)
                return 0;
            const auto &[s, label] = *at;
            if (auto f = s.Get<float>(label))
                *out = *f;
            else if (auto d = s.Get<double>(label))
                *out = *d;
            else
                return 0;
            return 1;
        });
    }

    int dl_gff3_struct_id(const dl_gff3 *gff, const char *path, uint32_t *out)
    {
        return Guard([&]() -> int {
            // "A/B[2]/": the struct the path names, with an empty last label.
            const auto at = gff->Find(std::string(path) + "/");
            if (!at)
                return 0;
            *out = at->first.Id();
            return 1;
        });
    }

    // -- Templates through the typed views

    dl_template *dl_template_parse(const uint8_t *data, size_t len, int kind)
    {
        return Guard([&]() -> dl_template * {
            auto out = std::make_unique<dl_template>();
            out->bytes = Copied(data, len);
            out->file = core::gff3::File::Parse(out->bytes);
            if (!out->file)
            {
                Fail("not a GFF3 file");
                return nullptr;
            }
            out->kind = kind;
            if (kind == DL_TEMPLATE_UTI)
            {
                out->item = core::templates::uti::Item::Of(*out->file);
            }
            else if (kind == DL_TEMPLATE_UTP)
            {
                out->placeable = core::templates::utp::Placeable::Of(*out->file);
            }
            else if (kind == DL_TEMPLATE_UTM)
            {
                out->store = core::templates::utm::Store::Of(*out->file);
            }
            else if (kind == DL_TEMPLATE_UTT)
            {
                out->trigger = core::templates::utt::Trigger::Of(*out->file);
            }
            else
            {
                out->creature = core::templates::utc::Creature::Of(*out->file);
                if (out->creature)
                    out->look = out->creature->Appearance_Data();
            }
            if (!out->creature && !out->item && !out->placeable && !out->store && !out->trigger)
            {
                Fail("a GFF3 file with no top struct");
                return nullptr;
            }
            return out.release();
        });
    }

    void dl_template_free(dl_template *t)
    {
        delete t;
    }

    int dl_template_int(const dl_template *t, uint32_t field, int64_t *out)
    {
        return Guard([&]() -> int {
            const auto put = [&](const auto &v) {
                if (!v)
                    return 0;
                *out = static_cast<int64_t>(*v);
                return 1;
            };
            if (const auto &c = t->creature)
            {
                switch (field)
                {
                case DL_UTC_GROUP_ID: return put(c->GroupId());
                case DL_UTC_TEAM_ID: return put(c->TeamId());
                case DL_UTC_RANK: return put(c->Rank());
                case DL_UTC_TREASURE_CATEGORY: return put(c->TreasureCategory());
                case DL_UTC_PLOT: return put(c->Plot());
                case DL_UTC_IS_PLOT_GIVER: return put(c->IsPlotGiver());
                case DL_UTC_HEALTH: return put(c->Health());
                case DL_UTC_MAX_HEALTH: return put(c->MaxHealth());
                case DL_UTC_IMMORTAL: return put(c->Immortal());
                case DL_UTC_COMBATANT: return put(c->Combatant());
                case DL_UTC_RACE: return put(c->Race());
                case DL_UTC_PACKAGE: return put(c->Package());
                case DL_UTC_PACKAGE_AI: return put(c->PackageAI());
                case DL_UTC_PERCEPTION_CLASS: return put(c->PerceptionClass());
                case DL_UTC_CHAR_TYPE: return put(c->CharType());
                default: break;
                }
                if (const auto &l = t->look)
                {
                    switch (field)
                    {
                    case DL_UTC_GENDER: return put(l->Gender());
                    case DL_UTC_APPEARANCE_TYPE: return put(l->Appearance_Type());
                    case DL_UTC_HAIR_COLOR: return put(l->HairColor());
                    case DL_UTC_SKIN_TINT: return put(l->SkinTint());
                    case DL_UTC_EYES_COLOR: return put(l->EyesColor());
                    case DL_UTC_BODY_TINT: return put(l->BodyTint());
                    case DL_UTC_BODY_TINT_MASK: return put(l->BodyTintMask());
                    case DL_UTC_TATTOO_TINT: return put(l->TattooTint());
                    case DL_UTC_TATTOO: return put(l->Tattoo());
                    default: break;
                    }
                }
            }
            if (const auto &i = t->item)
            {
                switch (field)
                {
                case DL_UTI_BASE_ITEM: return put(i->BaseItem());
                case DL_UTI_MATERIAL: return put(i->Material());
                case DL_UTI_MATERIAL_PROGRESS: return put(i->MaterialProgress());
                case DL_UTI_COST: return put(i->Cost());
                case DL_UTI_PLOT: return put(i->Plot());
                case DL_UTI_UNIQUE: return put(i->Unique());
                case DL_UTI_DAMAGED: return put(i->Damaged());
                case DL_UTI_HERALDRY: return put(i->Heraldry());
                case DL_UTI_ABILITY_ID: return put(i->AbilityID());
                case DL_UTI_CRAFTING_RECIPE_ID: return put(i->CraftingRecipeID());
                case DL_UTI_MODEL_VARIATION: return put(i->ModelVariation());
                case DL_UTI_INV_SUBGROUP: return put(i->InvSubgroup());
                default: break;
                }
            }
            if (const auto &p = t->placeable)
            {
                switch (field)
                {
                case DL_UTP_GROUP_ID: return put(p->GroupId());
                case DL_UTP_TEAM_ID: return put(p->TeamId());
                case DL_UTP_RANK: return put(p->Rank());
                case DL_UTP_TREASURE_CATEGORY: return put(p->TreasureCategory());
                case DL_UTP_PLOT: return put(p->Plot());
                case DL_UTP_HEALTH: return put(p->Health());
                case DL_UTP_MAX_HEALTH: return put(p->MaxHealth());
                case DL_UTP_APPEARANCE: return put(p->Appearance());
                case DL_UTP_AUTO_REMOVE_KEY: return put(p->AutoRemoveKey());
                case DL_UTP_KEY_REQUIRED: return put(p->KeyRequired());
                case DL_UTP_PICK_LOCK: return put(p->PickLock());
                case DL_UTP_LOCKED: return put(p->Locked());
                case DL_UTP_USEABLE: return put(p->Useable());
                case DL_UTP_HAS_INVENTORY: return put(p->HasInventory());
                case DL_UTP_IS_BODY_BAG: return put(p->IsBodyBag());
                case DL_UTP_TYPE: return put(p->Type());
                case DL_UTP_TRAP_FLAG: return put(p->TrapFlag());
                default: break;
                }
            }
            if (const auto &g = t->trigger; g && field == DL_UTT_GROUP_ID)
                return put(g->GroupId());
            if (const auto &m = t->store)
            {
                switch (field)
                {
                case DL_UTM_MARK_UP: return put(m->MarkUp());
                case DL_UTM_MARK_DOWN: return put(m->MarkDown());
                default: break;
                }
            }
            return 0;
        });
    }

} // extern "C"

namespace
{
int PutText(const std::optional<std::string> &text, char *out, size_t capacity)
{
    if (capacity)
        out[0] = '\0';
    if (!text || capacity == 0)
        return 0;
    const auto n = std::min(text->size(), capacity - 1);
    std::memcpy(out, text->data(), n);
    out[n] = '\0';
    return 1;
}
} // namespace

extern "C"
{

    int dl_template_text(const dl_template *t, uint32_t field, char *out, size_t capacity)
    {
        return Guard([&]() -> int {
            if (const auto &c = t->creature)
            {
                switch (field)
                {
                case DL_UTC_TAG: return PutText(c->Tag(), out, capacity);
                case DL_UTC_EVENT_SCRIPT: return PutText(c->EventScript(), out, capacity);
                case DL_UTC_DIALOG_RES_REF: return PutText(c->DialogResRef(), out, capacity);
                case DL_UTC_CONVERSATION: return PutText(c->Conversation(), out, capacity);
                case DL_UTC_SOUND_SET: return PutText(c->SoundSet(), out, capacity);
                case DL_UTC_HEAD_MORPH:
                    return PutText(t->look ? t->look->HeadMorph() : std::nullopt, out, capacity);
                default: break;
                }
            }
            if (const auto &i = t->item)
            {
                switch (field)
                {
                case DL_UTI_TAG: return PutText(i->Tag(), out, capacity);
                case DL_UTI_ICON: return PutText(i->Icon(), out, capacity);
                case DL_UTI_SCRIPT: return PutText(i->Script(), out, capacity);
                default: break;
                }
            }
            if (const auto &p = t->placeable)
            {
                switch (field)
                {
                case DL_UTP_TAG: return PutText(p->Tag(), out, capacity);
                case DL_UTP_EVENT_SCRIPT: return PutText(p->EventScript(), out, capacity);
                case DL_UTP_CONVERSATION: return PutText(p->Conversation(), out, capacity);
                case DL_UTP_KEY_NAME: return PutText(p->KeyName(), out, capacity);
                default: break;
                }
            }
            if (const auto &g = t->trigger)
            {
                switch (field)
                {
                case DL_UTT_TAG: return PutText(g->Tag(), out, capacity);
                case DL_UTT_EVENT_SCRIPT: return PutText(g->EventScript(), out, capacity);
                default: break;
                }
            }
            if (const auto &m = t->store)
            {
                switch (field)
                {
                case DL_UTM_TAG: return PutText(m->Tag(), out, capacity);
                case DL_UTM_EVENT_SCRIPT: return PutText(m->EventScript(), out, capacity);
                default: break;
                }
            }
            if (capacity)
                out[0] = '\0';
            return 0;
        });
    }

    int dl_template_strref(const dl_template *t, uint32_t field, uint32_t *out)
    {
        return Guard([&]() -> int {
            std::optional<core::gff3::LocString> loc;
            if (t->creature && field == DL_UTC_LOC_NAME)
                loc = t->creature->LocName();
            else if (t->item && field == DL_UTI_LOCALIZED_NAME)
                loc = t->item->LocalizedName();
            else if (t->item && field == DL_UTI_DESCRIPTION)
                loc = t->item->Description();
            else if (t->placeable && field == DL_UTP_LOC_NAME)
                loc = t->placeable->LocName();
            else if (t->placeable && field == DL_UTP_DESCRIPTION)
                loc = t->placeable->Description();
            else if (t->placeable && field == DL_UTP_POPUP_TEXT)
                loc = t->placeable->LocPopupText();
            else if (t->store && field == DL_UTM_LOC_NAME)
                loc = t->store->LocName();
            if (!loc)
                return 0;
            *out = loc->strref;
            return 1;
        });
    }

    int dl_template_loc_text(const dl_template *t, uint32_t field, const dl_strings *strings, char *out,
                             size_t capacity)
    {
        return Guard([&]() -> int {
            std::optional<core::gff3::LocString> loc;
            if (t->creature && field == DL_UTC_LOC_NAME)
                loc = t->creature->LocName();
            else if (t->item && field == DL_UTI_LOCALIZED_NAME)
                loc = t->item->LocalizedName();
            else if (t->item && field == DL_UTI_DESCRIPTION)
                loc = t->item->Description();
            else if (t->placeable && field == DL_UTP_LOC_NAME)
                loc = t->placeable->LocName();
            else if (t->placeable && field == DL_UTP_DESCRIPTION)
                loc = t->placeable->Description();
            else if (t->placeable && field == DL_UTP_POPUP_TEXT)
                loc = t->placeable->LocPopupText();
            else if (t->store && field == DL_UTM_LOC_NAME)
                loc = t->store->LocName();
            if (!loc || !strings || !strings->strings)
            {
                if (capacity)
                    out[0] = '\0';
                return -1;
            }
            const std::string text = Utf8(core::install::TextOf(*loc, *strings->strings));
            if (capacity)
            {
                const auto n = std::min(text.size(), capacity - 1);
                std::memcpy(out, text.data(), n);
                out[n] = '\0';
            }
            return static_cast<int>(text.size());
        });
    }

    uint32_t dl_template_count(const dl_template *t, uint32_t list)
    {
        return Guard([&]() -> uint32_t {
            t->Make();
            switch (list)
            {
            case DL_UTC_PART_LIST: return static_cast<uint32_t>(t->parts.size());
            case DL_UTC_EQUIP_ITEM_LIST: return static_cast<uint32_t>(t->equipped.size());
            case DL_UTC_ITEM_LIST: return static_cast<uint32_t>(t->carried.size());
            case DL_UTC_VAR_TABLE: return static_cast<uint32_t>(t->creatureVars.size());
            case DL_UTC_TALENT_LIST: return static_cast<uint32_t>(t->talents.size());
            case DL_UTC_SPELL_LIST: return static_cast<uint32_t>(t->spells.size());
            case DL_UTC_SKILL_LIST: return static_cast<uint32_t>(t->skills.size());
            case DL_UTI_PROPERTIES_LIST: return static_cast<uint32_t>(t->properties.size());
            case DL_UTI_VAR_TABLE: return static_cast<uint32_t>(t->itemVars.size());
            case DL_UTP_ITEM_LIST: return static_cast<uint32_t>(t->placeableItems.size());
            case DL_UTP_VAR_TABLE: return static_cast<uint32_t>(t->placeableVars.size());
            case DL_UTM_STOCK: return static_cast<uint32_t>(t->stock.size());
            case DL_UTM_WILL_NOT_BUY: return static_cast<uint32_t>(t->willNotBuy.size());
            case DL_UTM_WILL_ONLY_BUY: return static_cast<uint32_t>(t->willOnlyBuy.size());
            case DL_UTM_VAR_TABLE: return static_cast<uint32_t>(t->storeVars.size());
            case DL_UTT_VAR_TABLE: return static_cast<uint32_t>(t->triggerVars.size());
            default: return 0;
            }
        });
    }

    int dl_template_entry_int(const dl_template *t, uint32_t list, uint32_t at, uint32_t field, int64_t *out)
    {
        return Guard([&]() -> int {
            const auto put = [&](const auto &v) {
                if (!v)
                    return 0;
                *out = static_cast<int64_t>(*v);
                return 1;
            };
            t->Make();
            // Each list's entries are their own class, so each is asked on its own.
            const auto of = [&](const auto &entries) -> const auto * {
                return at < entries.size() ? &entries[at] : nullptr;
            };
            switch (list)
            {
            case DL_UTC_PART_LIST:
                if (const auto *e = of(t->parts); e && field == DL_ENTRY_PART_VARIATION)
                    return put(e->PartVariation());
                break;
            case DL_UTC_EQUIP_ITEM_LIST:
                if (const auto *e = of(t->equipped))
                    switch (field)
                    {
                    case DL_ENTRY_STEALABLE: return put(e->Stealable());
                    case DL_ENTRY_DROPPABLE: return put(e->Droppable());
                    case DL_ENTRY_SET_NUMBER: return put(e->SetNumber());
                    case DL_ENTRY_STACK_SIZE: return put(e->StackSize());
                    default: break;
                    }
                break;
            case DL_UTC_ITEM_LIST:
                if (const auto *e = of(t->carried))
                    switch (field)
                    {
                    case DL_ENTRY_STEALABLE: return put(e->Stealable());
                    case DL_ENTRY_DROPPABLE: return put(e->Droppable());
                    case DL_ENTRY_STACK_SIZE: return put(e->StackSize());
                    default: break;
                    }
                break;
            case DL_UTC_VAR_TABLE:
                if (const auto *e = of(t->creatureVars))
                    switch (field)
                    {
                    case DL_ENTRY_VAR_TYPE: return put(e->Type());
                    case DL_ENTRY_VAR_INT: return put(e->Value());
                    default: break;
                    }
                break;
            case DL_UTI_VAR_TABLE:
                if (const auto *e = of(t->itemVars))
                    switch (field)
                    {
                    case DL_ENTRY_VAR_TYPE: return put(e->Type());
                    case DL_ENTRY_VAR_INT: return put(e->Value());
                    default: break;
                    }
                break;
            case DL_UTP_VAR_TABLE:
                if (const auto *e = of(t->placeableVars))
                    switch (field)
                    {
                    case DL_ENTRY_VAR_TYPE: return put(e->Type());
                    case DL_ENTRY_VAR_INT: return put(e->Value());
                    default: break;
                    }
                break;
            case DL_UTT_VAR_TABLE:
                if (const auto *e = of(t->triggerVars))
                    switch (field)
                    {
                    case DL_ENTRY_VAR_TYPE: return put(e->Type());
                    case DL_ENTRY_VAR_INT: return put(e->Value());
                    default: break;
                    }
                break;
            case DL_UTM_VAR_TABLE:
                if (const auto *e = of(t->storeVars))
                    switch (field)
                    {
                    case DL_ENTRY_VAR_TYPE: return put(e->Type());
                    case DL_ENTRY_VAR_INT: return put(e->Value());
                    default: break;
                    }
                break;
            case DL_UTP_ITEM_LIST:
                if (const auto *e = of(t->placeableItems); e && field == DL_ENTRY_STACK_SIZE)
                    return put(e->StackSize());
                break;
            case DL_UTM_STOCK:
                if (const auto *e = of(t->stock))
                    switch (field)
                    {
                    case DL_ENTRY_STACK_SIZE: return put(e->StackSize());
                    case DL_ENTRY_INFINITE: return put(e->Infinite());
                    default: break;
                    }
                break;
            case DL_UTM_WILL_NOT_BUY:
                if (const auto *e = of(t->willNotBuy); e && field == DL_ENTRY_BASE_ITEM)
                    return put(e->BaseItem());
                break;
            case DL_UTM_WILL_ONLY_BUY:
                if (const auto *e = of(t->willOnlyBuy); e && field == DL_ENTRY_BASE_ITEM)
                    return put(e->BaseItem());
                break;
            case DL_UTC_TALENT_LIST:
                if (const auto *e = of(t->talents); e && field == DL_ENTRY_TALENT_NUMBER)
                    return put(e->TalentNumber());
                break;
            case DL_UTC_SPELL_LIST:
                if (const auto *e = of(t->spells); e && field == DL_ENTRY_SPELL_NUMBER)
                    return put(e->SpellNumber());
                break;
            case DL_UTC_SKILL_LIST:
                if (const auto *e = of(t->skills); e && field == DL_ENTRY_SKILL_ID)
                    return put(e->SkillID());
                break;
            case DL_UTI_PROPERTIES_LIST:
                if (const auto *e = of(t->properties))
                    switch (field)
                    {
                    case DL_ENTRY_PROPERTY_ID: return put(e->PropertyID());
                    case DL_ENTRY_PROPERTY_POWER: return put(e->PropertyPower());
                    default: break;
                    }
                break;
            default: break;
            }
            return 0;
        });
    }

    int dl_template_entry_text(const dl_template *t, uint32_t list, uint32_t at, uint32_t field, char *out,
                               size_t capacity)
    {
        return Guard([&]() -> int {
            t->Make();
            if (capacity)
                out[0] = '\0';
            if (list == DL_UTC_EQUIP_ITEM_LIST && field == DL_ENTRY_TEMPLATE_RES_REF)
                return at < t->equipped.size() ? PutText(t->equipped[at].TemplateResRef(), out, capacity) : 0;
            if (list == DL_UTC_ITEM_LIST && field == DL_ENTRY_TEMPLATE_RES_REF)
                return at < t->carried.size() ? PutText(t->carried[at].TemplateResRef(), out, capacity) : 0;
            // A variable's Value is typed int by the schema; a string or resource variable holds it as its own type
            // (the file's, by Type), read from the entry's struct.
            const auto var = [&](const core::templates::StructView &e, const std::optional<std::string> &name) {
                if (field == DL_ENTRY_VAR_NAME)
                    return PutText(name, out, capacity);
                if (field == DL_ENTRY_VAR_TEXT)
                {
                    auto text = e.Struct().ResRef("Value");
                    if (!text)
                        text = e.Struct().String("Value");
                    return PutText(text, out, capacity);
                }
                return 0;
            };
            if (list == DL_UTP_ITEM_LIST && field == DL_ENTRY_TEMPLATE_RES_REF)
                return at < t->placeableItems.size() ? PutText(t->placeableItems[at].TemplateResRef(), out, capacity)
                                                     : 0;
            if (list == DL_UTM_STOCK && field == DL_ENTRY_INVENTORY_RES)
                return at < t->stock.size() ? PutText(t->stock[at].InventoryRes(), out, capacity) : 0;
            if (list == DL_UTP_VAR_TABLE && at < t->placeableVars.size())
                return var(t->placeableVars[at], t->placeableVars[at].Name());
            if (list == DL_UTM_VAR_TABLE && at < t->storeVars.size())
                return var(t->storeVars[at], t->storeVars[at].Name());
            if (list == DL_UTT_VAR_TABLE && at < t->triggerVars.size())
                return var(t->triggerVars[at], t->triggerVars[at].Name());
            if (list == DL_UTC_VAR_TABLE && at < t->creatureVars.size())
                return var(t->creatureVars[at], t->creatureVars[at].Name());
            if (list == DL_UTI_VAR_TABLE && at < t->itemVars.size())
                return var(t->itemVars[at], t->itemVars[at].Name());
            return 0;
        });
    }

    int dl_template_entry_float(const dl_template *t, uint32_t list, uint32_t at, uint32_t field, double *out)
    {
        return Guard([&]() -> int {
            t->Make();
            if (field != DL_ENTRY_VAR_FLOAT)
                return 0;
            const core::templates::StructView *e = nullptr;
            if (list == DL_UTC_VAR_TABLE && at < t->creatureVars.size())
                e = &t->creatureVars[at];
            else if (list == DL_UTI_VAR_TABLE && at < t->itemVars.size())
                e = &t->itemVars[at];
            else if (list == DL_UTP_VAR_TABLE && at < t->placeableVars.size())
                e = &t->placeableVars[at];
            else if (list == DL_UTM_VAR_TABLE && at < t->storeVars.size())
                e = &t->storeVars[at];
            else if (list == DL_UTT_VAR_TABLE && at < t->triggerVars.size())
                e = &t->triggerVars[at];
            if (!e)
                return 0;
            if (const auto f = e->Struct().Get<float>("Value"))
                *out = *f;
            else if (const auto d = e->Struct().Get<double>("Value"))
                *out = *d;
            else
                return 0;
            return 1;
        });
    }

    int dl_template_entry_id(const dl_template *t, uint32_t list, uint32_t at, uint32_t *out)
    {
        return Guard([&]() -> int {
            t->Make();
            const auto id = [&](const auto &entries) {
                if (at >= entries.size())
                    return 0;
                *out = entries[at].Struct().Id();
                return 1;
            };
            switch (list)
            {
            case DL_UTC_PART_LIST: return id(t->parts);
            case DL_UTC_EQUIP_ITEM_LIST: return id(t->equipped);
            case DL_UTC_ITEM_LIST: return id(t->carried);
            case DL_UTP_ITEM_LIST: return id(t->placeableItems);
            default: return 0;
            }
        });
    }

    // -- Table cells

} // extern "C"

namespace
{
int WriteCell(const core::GdaFile::Cell &cell, double *number, char *text, size_t capacity)
    {
        if (const auto *f = std::get_if<double>(&cell))
        {
            *number = *f;
            return 1;
        }
        if (const auto *n = std::get_if<std::int64_t>(&cell))
        {
            *number = static_cast<double>(*n);
            return 1;
        }
        if (const auto *w = std::get_if<std::wstring>(&cell))
        {
            const auto t = Utf8(*w);
            if (capacity)
            {
                const auto k = std::min(t.size(), capacity - 1);
                std::memcpy(text, t.data(), k);
                text[k] = '\0';
            }
            return 2;
        }
        return 0;
    }

// An animation tree by its file's name, kept on the index once read; null where there is none.
const core::anb::Tree *TreeNamed(const dl_index *index, std::string name)
{
    for (auto &c : name)
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    // Threads ask (a warm-up beside the main one, the pool's): the map is filled under one lock.
    const std::scoped_lock held(index->treesLock);
    if (const auto found = index->trees.find(name); found != index->trees.end())
        return found->second ? &*found->second : nullptr;
    const auto *copies = index->index->Find(name);
    // Read may throw ReadError: the slot is made after it, so a failed read is asked for again, not kept as absent.
    const auto bytes = copies && !copies->empty() ? index->index->Read(copies->front()) : std::nullopt;
    auto &slot = index->trees[name];
    if (bytes)
        if (const auto file = core::gff4::File::Parse(*bytes))
            slot = core::anb::TreeOf(*file);
    return slot ? &*slot : nullptr;
}

// A text cell of a merged table's row by its ID; empty for none.
std::string MergedText(const core::m2da::Merged *table, std::int64_t row, std::string_view column)
{
    if (table == nullptr)
        return {};
    const auto *taken = core::m2da::Taken(*table, row);
    const auto *cell = taken ? core::m2da::CellOf(*table, *taken, column) : nullptr;
    if (const auto *text = cell ? std::get_if<std::wstring>(cell) : nullptr)
        return Utf8(*text);
    return {};
}

// A merged table by its number in m2da_base (a worksheet's id): the index merges it once and keeps it.
const core::m2da::Merged *MergedOf(const dl_index *index, std::int64_t table)
{
    return index->index->Worksheet(table);
}
} // namespace

// A row handed out whole: each cell with its column's hash, a text cell's UTF-8 kept for the caller.
struct dl_row
{
    struct Cell
    {
        std::uint32_t hash = 0;
        int kind = 0; // 1 a number, 2 text, 0 none
        double number = 0;
        std::string text;
    };
    std::vector<Cell> cells;

    dl_row(const std::vector<core::GdaFile::Column> &columns, const std::vector<core::GdaFile::Cell> &row)
    {
        for (std::size_t i = 0; i < columns.size() && i < row.size(); ++i)
        {
            Cell &c = cells.emplace_back();
            c.hash = columns[i].hash;
            if (const auto *f = std::get_if<double>(&row[i]))
                c.kind = 1, c.number = *f;
            else if (const auto *n = std::get_if<std::int64_t>(&row[i]))
                c.kind = 1, c.number = static_cast<double>(*n);
            else if (const auto *w = std::get_if<std::wstring>(&row[i]))
                c.kind = 2, c.text = Utf8(*w);
        }
    }
};

extern "C"
{
    int dl_table_cell(const dl_index *index, const char *table, int32_t row, const char *column, double *number,
                      char *text, size_t capacity)
    {
        return Guard([&]() -> int {
            const auto gda = index->index->Table(table);
            const auto wanted = gda ? gda->ColumnOf(column) : std::nullopt;
            if (!wanted || !gda->ColumnOf("ID"))
            {
                Fail(std::string("no ID or ") + column + " in " + table);
                return 0;
            }
            // The row by its ID and the column by its hash, both kept on the table as it is read (DAOLib #274).
            if (const auto *r = gda->Row(row))
                return WriteCell((*r)[*wanted], number, text, capacity);
            Fail(std::string(table) + " has no row " + std::to_string(row));
            return 0;
        });
    }

    int64_t dl_table_rows(const dl_index *index, const char *table, int32_t *ids, size_t capacity)
    {
        return Guard([&]() -> int64_t {
            const auto gda = index->index->Table(table);
            const auto key = gda ? gda->ColumnOf("ID") : std::nullopt;
            if (!key)
            {
                Fail(std::string("no table ") + table + " with an ID column");
                return -1;
            }
            int64_t count = 0;
            for (const auto &r : gda->Rows())
                if (const auto *id = std::get_if<std::int64_t>(&r[*key]))
                {
                    if (static_cast<size_t>(count) < capacity)
                        ids[count] = static_cast<int32_t>(*id);
                    ++count;
                }
            return count;
        });
    }

    int64_t dl_prefix_files(const dl_index *index, const char *prefix, char *out, size_t capacity)
    {
        return Guard([&]() -> int64_t {
            // As core's MergedSheet gathers a worksheet's parts (Install.cpp): every .gda the game has a copy of
            // whose stem starts with the prefix, sorted into the order the game lists its files.
            std::string start(prefix);
            std::ranges::transform(start, start.begin(), [](unsigned char c) { return std::tolower(c); });
            std::vector<core::install::NamedCopy> files;
            for (const auto &[name, copies] : index->index->Resources())
                if (name.ends_with(".gda") && name.starts_with(start) && !copies.empty() &&
                    copies.front().unused == core::install::Unused::No)
                    files.push_back({name, copies.front()});
            index->index->SortFiles(files);
            std::string list;
            for (const auto &f : files)
                list += f.name + '\n';
            if (out != nullptr && capacity > 0)
                std::memcpy(out, list.data(), std::min(capacity, list.size()));
            return static_cast<int64_t>(list.size());
        });
    }

    int64_t dl_listed_files(const dl_index *index, const char *extension, char *out, size_t capacity)
    {
        return Guard([&]() -> int64_t {
            // Core's Index::Listed (DAOLib dev/FILES.md): every file of the type the game has a copy of, in the order
            // the game lists them, as WorldMap::LoadMapResources (0x00701990) takes its .map files.
            std::string type(extension);
            std::ranges::transform(type, type.begin(), [](unsigned char c) { return std::tolower(c); });
            std::string list;
            for (const auto &f : index->index->Listed(type))
                list += f.name + '\n';
            if (out != nullptr && capacity > 0)
                std::memcpy(out, list.data(), std::min(capacity, list.size()));
            return static_cast<int64_t>(list.size());
        });
    }

    int dl_full_face_eyes(const char *eyes, char *out, size_t capacity)
    {
        return Guard([&]() -> int {
            const std::string_view in(eyes);
            const auto made = Utf8(core::character::FullFaceEyes(std::wstring(in.begin(), in.end())));
            if (made.size() + 1 > capacity)
                return 0;
            std::memcpy(out, made.c_str(), made.size() + 1);
            return 1;
        });
    }

    dl_conversation *dl_conversation_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_conversation * {
            auto out = std::make_unique<dl_conversation>();
            out->bytes = Copied(data, len);
            out->file = core::ConversationFile::Parse(out->bytes);
            if (!out->file)
            {
                Fail("not a conversation");
                return nullptr;
            }
            for (std::uint32_t i = 0; i < out->file->LineCount(); ++i)
            {
                auto line = out->file->Line(i);
                if (!line)
                {
                    out->lines.emplace_back();
                    continue;
                }
                dl_conversation::Line l{*line,
                                        Utf8(line->speaker),
                                        Utf8(line->listener),
                                        Utf8(line->condition.plot),
                                        Utf8(line->condition.script),
                                        Utf8(line->action.plot),
                                        Utf8(line->action.script),
                                        {}};
                for (const auto &s : line->switches)
                    l.switchTags.push_back(Utf8(s.tag));
                l.cutscene = Utf8(line->cutscene);
                l.stage = Utf8(line->stageName);
                l.slideShowTexture = Utf8(line->slideShowTexture);
                out->lines.emplace_back(std::move(l));
            }
            out->starts = out->file->Starts();
            out->voiceBank = Utf8(out->file->VoiceBank());
            out->end = out->file->End();
            out->endPlot = Utf8(out->end.plot);
            out->endScript = Utf8(out->end.script);
            return out.release();
        });
    }

    void dl_conversation_free(dl_conversation *conversation)
    {
        delete conversation;
    }

    uint32_t dl_conversation_switch_count(const dl_conversation *conversation, uint32_t at)
    {
        return at < conversation->lines.size() && conversation->lines[at]
                   ? static_cast<uint32_t>(conversation->lines[at]->line.switches.size())
                   : 0;
    }

    int32_t dl_conversation_switch(const dl_conversation *conversation, uint32_t at, uint32_t index, const char **tag)
    {
        if (index >= dl_conversation_switch_count(conversation, at))
            return 0;
        const auto &l = *conversation->lines[at];
        *tag = l.switchTags[index].c_str();
        return static_cast<int32_t>(l.line.switches[index].value);
    }

    int dl_conversation_line_has_cutscene(const dl_conversation *conversation, uint32_t at)
    {
        if (at >= conversation->lines.size() || !conversation->lines[at])
            return 0;
        const auto &l = conversation->lines[at]->line;
        return l.hasCut ? 1 : 0; // LineHasCut (0x007EFC30): the cut field holds a CUTR or a CUT
    }

    int dl_conversation_line_cut(const dl_conversation *conversation, uint32_t at, const char **cutscene,
                                 const char **stage, uint8_t *at_current_location, uint8_t *in_line)
    {
        if (at >= conversation->lines.size() || !conversation->lines[at])
            return 0;
        const auto &l = *conversation->lines[at];
        *cutscene = l.cutscene.c_str();
        *stage = l.stage.c_str();
        *at_current_location = l.line.stageAtCurrentLocation ? 1 : 0;
        *in_line = l.line.cutsceneInLine ? 1 : 0;
        return 1;
    }

    const char *dl_conversation_line_slideshow(const dl_conversation *conversation, uint32_t at)
    {
        if (at >= conversation->lines.size() || !conversation->lines[at])
            return "";
        return conversation->lines[at]->slideShowTexture.c_str();
    }

    dl_cutscene *dl_conversation_line_cutscene(const dl_conversation *conversation, uint32_t at)
    {
        return Guard([&]() -> dl_cutscene * {
            auto cutscene = conversation->file->LineCutscene(at);
            if (!cutscene)
            {
                Fail("the line holds no cutscene");
                return nullptr;
            }
            return CutsceneHandle(std::move(*cutscene));
        });
    }

    uint32_t dl_conversation_line_count(const dl_conversation *conversation)
    {
        return static_cast<uint32_t>(conversation->lines.size());
    }

    int dl_conversation_line(const dl_conversation *conversation, uint32_t at, uint8_t *kind, uint32_t *text,
                             const char **speaker, const char **listener, int32_t *icon, dl_plot_check *condition,
                             dl_plot_check *action, uint8_t *fast_path, uint8_t *skip)
    {
        if (at >= conversation->lines.size() || !conversation->lines[at])
            return 0;
        const auto &l = *conversation->lines[at];
        *kind = l.line.kind == core::ConversationLine::Kind::Player ? 1 : 0;
        *text = l.line.text;
        *speaker = l.speaker.c_str();
        *listener = l.listener.c_str();
        *icon = l.line.icon;
        *condition = {l.conditionPlot.c_str(), l.line.condition.flag, l.line.condition.test,
                      l.conditionScript.c_str(), l.line.condition.parameter};
        *action = {l.actionPlot.c_str(), l.line.action.flag, l.line.action.test, l.actionScript.c_str(),
                   l.line.action.parameter};
        *fast_path = l.line.fastPath ? 1 : 0;
        *skip = l.line.skip ? 1 : 0;
        return 1;
    }

    int dl_conversation_line_play(const dl_conversation *conversation, uint32_t at, uint8_t *ambient, uint8_t *no_vo,
                                  uint8_t *revert, uint32_t *animation)
    {
        if (at >= conversation->lines.size() || !conversation->lines[at])
            return 0;
        const auto &l = conversation->lines[at]->line;
        *ambient = l.ambient ? 1 : 0;
        *no_vo = l.noVoInGame ? 1 : 0;
        *revert = l.revertAnimation ? 1 : 0;
        *animation = l.animation;
        return 1;
    }

    int32_t dl_conversation_line_visibility(const dl_conversation *conversation, uint32_t at)
    {
        return at < conversation->lines.size() && conversation->lines[at] ? conversation->lines[at]->line.visibility
                                                                          : 0;
    }

    uint32_t dl_conversation_child_count(const dl_conversation *conversation, uint32_t at)
    {
        return at < conversation->lines.size() && conversation->lines[at]
                   ? static_cast<uint32_t>(conversation->lines[at]->line.children.size())
                   : 0;
    }

    uint32_t dl_conversation_child(const dl_conversation *conversation, uint32_t at, uint32_t child)
    {
        return child < dl_conversation_child_count(conversation, at) ? conversation->lines[at]->line.children[child]
                                                                        : 0xFFFFFFFF;
    }

    void dl_conversation_end(const dl_conversation *conversation, dl_plot_check *end)
    {
        *end = {conversation->endPlot.c_str(), conversation->end.flag, static_cast<uint8_t>(conversation->end.value ? 1 : 0),
                conversation->endScript.c_str(), conversation->end.parameter};
    }

    const char *dl_conversation_voice_bank(const dl_conversation *conversation)
    {
        return conversation->voiceBank.c_str();
    }

    uint32_t dl_conversation_start_count(const dl_conversation *conversation)
    {
        return static_cast<uint32_t>(conversation->starts.size());
    }

    uint32_t dl_conversation_start(const dl_conversation *conversation, uint32_t at)
    {
        return at < conversation->starts.size() ? conversation->starts[at] : 0xFFFFFFFF;
    }

    dl_walk_patches *dl_walk_patches_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_walk_patches * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "walk patches"))
                return nullptr;
            auto out = std::make_unique<dl_walk_patches>();
            out->patches = core::navigation::PatchesOf(*parsed.file);
            return out.release();
        });
    }

    void dl_walk_patches_free(dl_walk_patches *patches)
    {
        delete patches;
    }

    uint32_t dl_walk_patches_count(const dl_walk_patches *patches)
    {
        return static_cast<uint32_t>(patches->patches.size());
    }

    int dl_walk_patch(const dl_walk_patches *patches, uint32_t state, int32_t *columns, int32_t *rows, float *cell_size,
                      float base[2], float *padding)
    {
        if (state >= patches->patches.size())
            return 0;
        const auto &p = patches->patches[state];
        *columns = p.columns;
        *rows = p.rows;
        *cell_size = p.cellSize;
        base[0] = p.base[0];
        base[1] = p.base[1];
        *padding = p.padding;
        return 1;
    }

    const uint8_t *dl_walk_patch_cells(const dl_walk_patches *patches, uint32_t state)
    {
        return state < patches->patches.size() ? patches->patches[state].cells.data() : nullptr;
    }

    dl_cutscene *dl_cutscene_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_cutscene * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "cutscene"))
                return nullptr;
            auto cutscene = core::cutscene::CutsceneOf(*parsed.file);
            if (!cutscene)
            {
                Fail("not a cutscene");
                return nullptr;
            }
            return CutsceneHandle(std::move(*cutscene));
        });
    }

    void dl_cutscene_free(dl_cutscene *cutscene)
    {
        delete cutscene;
    }

    const char *dl_cutscene_end_script(const dl_cutscene *cutscene)
    {
        return cutscene->endScript.c_str();
    }

    const char *dl_cutscene_area(const dl_cutscene *cutscene)
    {
        return cutscene->area.c_str();
    }

    float dl_cutscene_run_time(const dl_cutscene *cutscene)
    {
        return cutscene->cutscene.runTime;
    }

    int dl_cutscene_area_required(const dl_cutscene *cutscene)
    {
        return cutscene->cutscene.areaRequired != 0 ? 1 : 0;
    }

    uint32_t dl_cutscene_actor_count(const dl_cutscene *cutscene)
    {
        return static_cast<uint32_t>(cutscene->cutscene.actors.size());
    }

    uint32_t dl_cutscene_fps(const dl_cutscene *cutscene)
    {
        return cutscene->cutscene.fps;
    }

    const char *dl_cutscene_blend_tree(const dl_cutscene *cutscene)
    {
        return cutscene->blendTree.c_str();
    }

    const char *dl_cutscene_stage(const dl_cutscene *cutscene)
    {
        return cutscene->stage.c_str();
    }

    int dl_cutscene_play_until_vo(const dl_cutscene *cutscene)
    {
        return cutscene->cutscene.playUntilVoCompletes != 0 ? 1 : 0;
    }

    const char *dl_cutscene_henchman_tag(const dl_cutscene *cutscene)
    {
        return cutscene->henchmanTag.c_str();
    }

    float dl_cutscene_shadow_radius(const dl_cutscene *cutscene)
    {
        return cutscene->cutscene.shadowRadius;
    }

    int dl_cutscene_enable_level_fbes(const dl_cutscene *cutscene)
    {
        return cutscene->cutscene.enableLevelFbes ? 1 : 0;
    }

    int dl_cutscene_light_occlusion(const dl_cutscene *cutscene)
    {
        return cutscene->cutscene.lightOcclusion ? 1 : 0;
    }

    uint32_t dl_cutscene_henchman_action_count(const dl_cutscene *cutscene)
    {
        return static_cast<uint32_t>(cutscene->cutscene.henchmanActions.size());
    }

    int dl_cutscene_actor_at(const dl_cutscene *cutscene, uint32_t at, dl_cutscene_actor *out)
    {
        if (at >= cutscene->cutscene.actors.size())
            return 0;
        const auto &a = cutscene->cutscene.actors[at];
        const auto &text = cutscene->actors[at];
        *out = {};
        out->name = text.name.c_str();
        out->id = a.id;
        out->model = text.model.c_str();
        out->creature = text.creature.c_str();
        out->mapping_tag = text.mappingTag.c_str();
        out->camera_target = a.cameraTarget;
        out->pose = a.pose;
        std::copy(a.originPosition.begin(), a.originPosition.end(), out->origin_position);
        std::copy(a.originOrientation.begin(), a.originOrientation.end(), out->origin_orientation);
        std::copy(a.finalPosition.begin(), a.finalPosition.end(), out->final_position);
        std::copy(a.finalOrientation.begin(), a.finalOrientation.end(), out->final_orientation);
        out->master = a.master;
        out->scale = a.scale;
        out->actions = static_cast<uint32_t>(a.actions.size());
        out->inventory = a.inventory;
        out->pose_humanoid = a.poseHumanoid;
        out->ambient_anim = a.ambientAnim;
        out->crust_parent = a.crustParent;
        out->transition_delay = a.transitionDelay;
        out->previous_pose = a.previousPose;
        out->lod = a.lod;
        out->pose_speed = a.poseSpeed;
        return 1;
    }

    // An actor's action; null where there is none.
    static const core::cutscene::Action *ActionOf(const dl_cutscene *cutscene, uint32_t actor, uint32_t at)
    {
        const auto &actors = cutscene->cutscene.actors;
        if (actor > actors.size())
            return nullptr;
        // The index after the last actor is the henchman's list (CutsceneHenchmanActions).
        const auto &list = actor == actors.size() ? cutscene->cutscene.henchmanActions : actors[actor].actions;
        if (at >= list.size())
            return nullptr;
        return &list[at];
    }

    int dl_cutscene_action_at(const dl_cutscene *cutscene, uint32_t actor, uint32_t at, dl_cutscene_action *out)
    {
        const auto *a = ActionOf(cutscene, actor, at);
        if (a == nullptr)
            return 0;
        const auto &text = cutscene->actors[actor].actions[at];
        *out = {};
        out->kind = text.kind.c_str();
        out->type = a->type;
        out->start = a->start;
        out->stop = a->stop;
        out->category = a->category;
        out->curves = static_cast<uint32_t>(a->curves.size());
        out->animation = text.animation.c_str();
        out->speed = a->speed;
        out->start_offset = a->startOffset;
        out->text = a->text.strref;
        out->vo_bank = text.voBank.c_str();
        out->fa_head_move = a->faHeadMove ? 1 : 0;
        out->no_vo_in_game = a->noVoInGame ? 1 : 0;
        out->sound = text.sound.c_str();
        out->actor = a->actor;
        out->node = a->node;
        out->tag = text.tag.c_str();
        out->look_at = text.lookAt.c_str();
        out->visible = a->visible ? 1 : 0;
        out->draw_main = a->drawMain ? 1 : 0;
        out->draw_off = a->drawOff ? 1 : 0;
        out->effect = text.effect.c_str();
        out->movie = text.movie.c_str();
        out->stage_camera_default = a->stageCameraDefault ? 1 : 0;
        out->stage_camera_henchman = a->stageCameraHenchman ? 1 : 0;
        out->look_speed = a->lookSpeed;
        out->realign_start = a->realignStart ? 1 : 0;
        out->realign_continue = a->realignContinue ? 1 : 0;
        out->shake_type = a->shakeType;
        out->shake_noise_type = a->shakeNoiseType;
        out->shake_correlated = a->shakeCorrelated ? 1 : 0;
        out->shake_seed = a->shakeSeed;
        out->shake_frequency = a->shakeFrequency;
        out->shake_roughness = a->shakeRoughness;
        out->shake_ramp_in = a->shakeRampIn;
        out->shake_ramp_out = a->shakeRampOut;
        out->link_is_target_crust = a->linkIsTargetCrust ? 1 : 0;
        out->link_use_offset = a->linkUseOffset ? 1 : 0;
        out->play_gad = a->playGad ? 1 : 0;
        out->blend_gad = a->blendGad ? 1 : 0;
        out->extend_gad = a->extendGad ? 1 : 0;
        out->apply_future_gads = a->applyFutureGads ? 1 : 0;
        out->link_to_movement = a->linkToMovement;
        out->cloth_physics = a->clothPhysics ? 1 : 0;
        out->gore = a->gore;
        if (a->fog.has_value())
        {
            out->has_fog = 1;
            out->fog_enabled = a->fog->enabled ? 1 : 0;
            for (int i = 0; i < 3; ++i)
                out->fog_color[i] = a->fog->color[static_cast<size_t>(i)];
            out->fog_intensity = a->fog->intensity;
            out->fog_cap = a->fog->cap;
            out->fog_zenith = a->fog->zenith;
        }
        return 1;
    }

    uint32_t dl_cutscene_action_gad_positions(const dl_cutscene *cutscene, uint32_t actor, uint32_t action, float *out,
                                              uint32_t capacity)
    {
        const auto *a = ActionOf(cutscene, actor, action);
        if (a == nullptr)
            return 0;
        for (uint32_t i = 0; i < capacity && i < a->gadPositions.size(); ++i)
        {
            const auto &key = a->gadPositions[i];
            out[i * 4] = key.time;
            std::memcpy(out + i * 4 + 1, key.position.data(), sizeof(float) * 3);
        }
        return static_cast<uint32_t>(a->gadPositions.size());
    }

    uint32_t dl_cutscene_action_gad_orientations(const dl_cutscene *cutscene, uint32_t actor, uint32_t action,
                                                 float *out, uint32_t capacity)
    {
        const auto *a = ActionOf(cutscene, actor, action);
        if (a == nullptr)
            return 0;
        for (uint32_t i = 0; i < capacity && i < a->gadOrientations.size(); ++i)
        {
            const auto &key = a->gadOrientations[i];
            out[i * 5] = key.time;
            std::memcpy(out + i * 5 + 1, key.orientation.data(), sizeof(float) * 4);
        }
        return static_cast<uint32_t>(a->gadOrientations.size());
    }

    uint32_t dl_cutscene_action_link_distances(const dl_cutscene *cutscene, uint32_t actor, uint32_t action, float *out,
                                               uint32_t capacity)
    {
        const auto *a = ActionOf(cutscene, actor, action);
        if (a == nullptr)
            return 0;
        for (uint32_t i = 0; i < capacity && i < a->linkToMoveDistance.size(); ++i)
            out[i] = a->linkToMoveDistance[i];
        return static_cast<uint32_t>(a->linkToMoveDistance.size());
    }

    int dl_gad_keys_position_at(const float *keys, size_t count, float time, float *xyz)
    {
        std::vector<core::gad::PositionKey> list(count);
        for (size_t i = 0; i < count; ++i)
        {
            list[i].time = keys[i * 4];
            std::memcpy(list[i].position.data(), keys + i * 4 + 1, sizeof(float) * 3);
        }
        const auto at = core::gad::PositionAt(list, time);
        if (!at)
            return 0;
        std::memcpy(xyz, at->data(), sizeof(float) * 3);
        return 1;
    }

    int dl_gad_keys_orientation_at(const float *keys, size_t count, float time, float *xyzw)
    {
        std::vector<core::gad::OrientationKey> list(count);
        for (size_t i = 0; i < count; ++i)
        {
            list[i].time = keys[i * 5];
            std::memcpy(list[i].orientation.data(), keys + i * 5 + 1, sizeof(float) * 4);
        }
        const auto at = core::gad::OrientationAt(list, time);
        if (!at)
            return 0;
        std::memcpy(xyzw, at->data(), sizeof(float) * 4);
        return 1;
    }

    uint32_t dl_cutscene_action_parameter_count(const dl_cutscene *cutscene, uint32_t actor, uint32_t action)
    {
        const auto *a = ActionOf(cutscene, actor, action);
        return a == nullptr ? 0 : static_cast<uint32_t>(a->parameters.size());
    }

    const char *dl_cutscene_action_parameter(const dl_cutscene *cutscene, uint32_t actor, uint32_t action, uint32_t at,
                                             float *value, int32_t *curve, int32_t *vector)
    {
        const auto *a = ActionOf(cutscene, actor, action);
        if (a == nullptr || at >= a->parameters.size())
            return nullptr;
        *value = a->parameters[at].value;
        *curve = a->parameters[at].curve;
        *vector = a->parameters[at].vector;
        return cutscene->actors[actor].actions[action].parameters[at].c_str();
    }

    uint32_t dl_cutscene_curve(const dl_cutscene *cutscene, uint32_t actor, uint32_t action, uint32_t curve,
                               float *base)
    {
        const auto *a = ActionOf(cutscene, actor, action);
        if (a == nullptr || curve >= a->curves.size())
            return 0;
        *base = a->curves[curve].base;
        return static_cast<uint32_t>(a->curves[curve].vertices.size());
    }

    // A vertex of a curve and the transition after it (none after the last).
    static void VertexOf(const core::cutscene::Curve &c, uint32_t at, float vertex[2], uint8_t *type, float control1[2],
                         float control2[2])
    {
        vertex[0] = c.vertices[at].time;
        vertex[1] = c.vertices[at].value;
        // The transition after the vertex to the next; none after the last.
        const core::cutscene::Transition none;
        const auto &t = at < c.transitions.size() ? c.transitions[at] : none;
        *type = t.type;
        control1[0] = t.control1.time;
        control1[1] = t.control1.value;
        control2[0] = t.control2.time;
        control2[1] = t.control2.value;
    }

    int dl_cutscene_curve_vertex(const dl_cutscene *cutscene, uint32_t actor, uint32_t action, uint32_t curve,
                                 uint32_t at, float vertex[2], uint8_t *type, float control1[2], float control2[2])
    {
        const auto *a = ActionOf(cutscene, actor, action);
        if (a == nullptr || curve >= a->curves.size() || at >= a->curves[curve].vertices.size())
            return 0;
        VertexOf(a->curves[curve], at, vertex, type, control1, control2);
        return 1;
    }

    void dl_cutscene_lod_origin(const dl_cutscene *cutscene, float position[3], float orientation[4])
    {
        std::memcpy(position, cutscene->cutscene.lodOriginPosition.data(), sizeof(float) * 3);
        std::memcpy(orientation, cutscene->cutscene.lodOriginOrientation.data(), sizeof(float) * 4);
    }

    uint32_t dl_cutscene_lod_curve_count(const dl_cutscene *cutscene)
    {
        return static_cast<uint32_t>(cutscene->cutscene.lodCurves.size());
    }

    uint32_t dl_cutscene_lod_curve(const dl_cutscene *cutscene, uint32_t curve, float *base)
    {
        if (curve >= cutscene->cutscene.lodCurves.size())
            return 0;
        *base = cutscene->cutscene.lodCurves[curve].base;
        return static_cast<uint32_t>(cutscene->cutscene.lodCurves[curve].vertices.size());
    }

    int dl_cutscene_lod_curve_vertex(const dl_cutscene *cutscene, uint32_t curve, uint32_t at, float vertex[2],
                                     uint8_t *type, float control1[2], float control2[2])
    {
        if (curve >= cutscene->cutscene.lodCurves.size() || at >= cutscene->cutscene.lodCurves[curve].vertices.size())
            return 0;
        VertexOf(cutscene->cutscene.lodCurves[curve], at, vertex, type, control1, control2);
        return 1;
    }

    float dl_curve_value_at(float base, const dl_curve_vertex *vertices, size_t count, float time)
    {
        core::cutscene::Curve curve;
        curve.base = base;
        for (size_t i = 0; i < count; ++i)
        {
            const auto &v = vertices[i];
            curve.vertices.push_back({v.time, v.value});
            if (i + 1 < count)
            {
                core::cutscene::Transition t;
                t.type = v.type;
                t.control1 = {v.control1[0], v.control1[1]};
                t.control2 = {v.control2[0], v.control2[1]};
                curve.transitions.push_back(t);
            }
        }
        return core::cutscene::ValueAt(curve, time);
    }

    dl_talk *dl_talk_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_talk * {
            auto out = std::make_unique<dl_talk>();
            out->bytes = Copied(data, len);
            out->file = core::TalkTableFile::Parse(out->bytes);
            if (!out->file)
            {
                Fail("not a talk table");
                return nullptr;
            }
            return out.release();
        });
    }

    void dl_talk_free(dl_talk *talk)
    {
        delete talk;
    }

    const char *dl_talk_string(dl_talk *talk, uint32_t id, int *found)
    {
        const auto s = talk->file->String(id);
        *found = s ? 1 : 0;
        talk->last = s ? Utf8(*s) : std::string();
        return talk->last.c_str();
    }

    dl_strings *dl_strings_build(const dl_index *index, int female)
    {
        return Guard([&]() -> dl_strings * {
            auto out = std::make_unique<dl_strings>();
            out->strings.emplace(*index->index, core::install::TalkTables(*index->index, female != 0));
            return out.release();
        });
    }

    void dl_strings_free(dl_strings *strings)
    {
        delete strings;
    }

    size_t dl_strings_table_count(const dl_strings *strings)
    {
        return strings->strings->Tables().size();
    }

    const char *dl_strings_table_name(const dl_strings *strings, size_t at, int *female)
    {
        thread_local std::string name;
        const auto &tables = strings->strings->Tables();
        if (at >= tables.size())
        {
            *female = 0;
            return nullptr;
        }
        name = tables[at].name;
        *female = tables[at].female ? 1 : 0;
        return name.c_str();
    }

    const char *dl_strings_lookup(const dl_strings *strings, uint32_t id, int gender, int *found, size_t *table)
    {
        thread_local std::string text;
        *found = 0;
        *table = 0;
        const auto &tables = strings->strings->Tables();
        for (const auto &hit : strings->strings->All(id))
        {
            if (gender >= 0 && tables[hit.table].female != (gender != 0))
                continue;
            text = Utf8(hit.text);
            *found = 1;
            *table = hit.table;
            return text.c_str();
        }
        text.clear();
        return text.c_str();
    }

    dl_campaign *dl_campaign_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_campaign * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "campaign"))
                return nullptr;
            auto campaign = core::campaign::CampaignOf(*parsed.file);
            if (!campaign)
            {
                Fail("not a campaign's info");
                return nullptr;
            }
            auto out = std::make_unique<dl_campaign>();
            out->campaign = std::move(*campaign);
            out->script = Utf8(out->campaign.script);
            out->entryArea = Utf8(out->campaign.entryArea);
            for (const auto &p : out->campaign.packages)
                out->packages.push_back(Utf8(p));
            for (const auto &v : out->campaign.variables)
            {
                out->names.push_back(Utf8(v.name));
                const auto *text = std::get_if<std::wstring>(&v.value);
                out->texts.push_back(text ? Utf8(*text) : std::string());
            }
            for (const auto &top : out->campaign.areas.children)
            {
                const std::string list = Utf8(top.tag);
                auto walk = [&](auto &self, const core::campaign::Node &node) -> void {
                    if (!node.area.empty())
                        out->areas.push_back({Utf8(node.area), Utf8(node.tag), list});
                    for (const auto &child : node.children)
                        self(self, child);
                };
                walk(walk, top);
            }
            return out.release();
        });
    }

    void dl_campaign_free(dl_campaign *campaign)
    {
        delete campaign;
    }

    const char *dl_campaign_script(const dl_campaign *campaign)
    {
        return campaign->script.c_str();
    }

    const char *dl_campaign_entry_area(const dl_campaign *campaign)
    {
        return campaign->entryArea.c_str();
    }

    void dl_campaign_entry(const dl_campaign *campaign, float position[3], float orientation[3])
    {
        for (int i = 0; i < 3; ++i)
        {
            position[i] = campaign->campaign.entryPosition[i];
            orientation[i] = campaign->campaign.entryOrientation[i];
        }
    }

    uint32_t dl_campaign_area_count(const dl_campaign *campaign)
    {
        return static_cast<uint32_t>(campaign->areas.size());
    }

    const char *dl_campaign_area(const dl_campaign *campaign, uint32_t at, const char **tag, const char **list)
    {
        *tag = "";
        *list = "";
        if (at >= campaign->areas.size())
            return "";
        const auto &a = campaign->areas[at];
        *tag = a[1].c_str();
        *list = a[2].c_str();
        return a[0].c_str();
    }

    uint32_t dl_campaign_package_count(const dl_campaign *campaign)
    {
        return static_cast<uint32_t>(campaign->packages.size());
    }

    const char *dl_campaign_package(const dl_campaign *campaign, uint32_t at)
    {
        return at < campaign->packages.size() ? campaign->packages[at].c_str() : "";
    }

    uint32_t dl_campaign_variable_count(const dl_campaign *campaign)
    {
        return static_cast<uint32_t>(campaign->campaign.variables.size());
    }

    const char *dl_campaign_variable(const dl_campaign *campaign, uint32_t at, uint8_t *type, uint8_t *kind,
                                     int32_t *integer, float *real, const char **text)
    {
        *type = 0;
        *kind = 0;
        *integer = 0;
        *real = 0;
        *text = "";
        if (at >= campaign->campaign.variables.size())
            return "";
        const auto &v = campaign->campaign.variables[at];
        *type = v.type;
        if (const auto *i = std::get_if<std::int32_t>(&v.value))
        {
            *kind = 1;
            *integer = *i;
        }
        else if (const auto *f = std::get_if<float>(&v.value))
        {
            *kind = 2;
            *real = *f;
        }
        else if (std::holds_alternative<std::wstring>(v.value))
        {
            *kind = 3;
            *text = campaign->texts[at].c_str();
        }
        return campaign->names[at].c_str();
    }

    dl_ncs *dl_ncs_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_ncs * {
            const auto bytes = Copied(data, len);
            auto script = core::ncs::ScriptOf(bytes);
            if (!script)
            {
                Fail("not a compiled script");
                return nullptr;
            }
            auto out = std::make_unique<dl_ncs>();
            out->script = std::move(*script);
            return out.release();
        });
    }

    void dl_ncs_free(dl_ncs *ncs)
    {
        delete ncs;
    }

    uint32_t dl_ncs_count(const dl_ncs *ncs)
    {
        return static_cast<uint32_t>(ncs->script.code.size());
    }

    int dl_ncs_whole(const dl_ncs *ncs, uint32_t *stopped)
    {
        *stopped = ncs->script.stopped;
        return ncs->script.whole ? 1 : 0;
    }

    void dl_ncs_instruction_at(const dl_ncs *ncs, uint32_t at, dl_ncs_instruction *out)
    {
        *out = {};
        if (at >= ncs->script.code.size())
            return;
        const auto &i = ncs->script.code[at];
        *out = {i.offset, static_cast<uint8_t>(i.opcode), i.type, i.length, i.value, i.second, i.third, i.real};
    }

    const char *dl_ncs_text(const dl_ncs *ncs, uint32_t at)
    {
        return at < ncs->script.code.size() ? ncs->script.code[at].text.c_str() : "";
    }

    const char *dl_ncs_disassemble(dl_ncs *ncs)
    {
        if (ncs->disassembly.empty())
            ncs->disassembly = core::ncs::Disassemble(ncs->script);
        return ncs->disassembly.c_str();
    }

    dl_ldf *dl_ldf_parse(const char *text, size_t len)
    {
        return Guard([&]() -> dl_ldf * {
            auto out = std::make_unique<dl_ldf>();
            out->ldf = core::ldf::LdfOf(std::string_view(text, len));
            return out.release();
        });
    }

    void dl_ldf_free(dl_ldf *ldf)
    {
        delete ldf;
    }

    uint32_t dl_ldf_count(const dl_ldf *ldf)
    {
        return static_cast<uint32_t>(ldf->ldf.functions.size());
    }

    int32_t dl_ldf_number(const dl_ldf *ldf, uint32_t at, uint32_t *parameters)
    {
        *parameters = 0;
        if (at >= ldf->ldf.functions.size())
            return -1;
        const auto &f = ldf->ldf.functions[at];
        *parameters = static_cast<uint32_t>(f.parameters.size());
        return f.number;
    }

    const char *dl_ldf_name(const dl_ldf *ldf, uint32_t at)
    {
        return at < ldf->ldf.functions.size() ? ldf->ldf.functions[at].name.c_str() : "";
    }

    const char *dl_ldf_returns(const dl_ldf *ldf, uint32_t at)
    {
        return at < ldf->ldf.functions.size() ? ldf->ldf.functions[at].returns.c_str() : "";
    }

    const char *dl_ldf_parameter(dl_ldf *ldf, uint32_t at, uint32_t parameter)
    {
        if (at >= ldf->ldf.functions.size() || parameter >= ldf->ldf.functions[at].parameters.size())
            return "";
        const auto &p = ldf->ldf.functions[at].parameters[parameter];
        ldf->scratch = p.type + " " + p.name;
        if (!p.defaultValue.empty())
            ldf->scratch += " = " + p.defaultValue;
        return ldf->scratch.c_str();
    }

    dl_plot *dl_plot_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_plot * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "a plot"))
                return nullptr;
            auto plot = core::plot::PlotOf(*parsed.file);
            if (!plot)
            {
                Fail("not a plot");
                return nullptr;
            }
            auto out = std::make_unique<dl_plot>();
            out->plot = std::move(*plot);
            const auto &p = out->plot;
            out->resref = Utf8(p.resref);
            out->guid = Utf8(p.guid);
            out->script = Utf8(p.script);
            out->journalImage = Utf8(p.journalImage);
            out->parent = Utf8(p.parent);
            out->parentGuid = Utf8(p.parentGuid);
            for (const auto &flag : p.flags)
            {
                dl_plot::Flag text{Utf8(flag.name), Utf8(flag.areaLocationTag), Utf8(flag.offerId), {}};
                for (const auto &assist : flag.assists)
                    text.assistTags.push_back(Utf8(assist.tag));
                out->flags.push_back(std::move(text));
            }
            return out.release();
        });
    }

    void dl_plot_free(dl_plot *plot)
    {
        delete plot;
    }

    const char *dl_plot_resref(const dl_plot *plot)
    {
        return plot->resref.c_str();
    }

    const char *dl_plot_guid(const dl_plot *plot)
    {
        return plot->guid.c_str();
    }

    uint32_t dl_plot_name(const dl_plot *plot)
    {
        return plot->plot.name.strref;
    }

    const char *dl_plot_script(const dl_plot *plot)
    {
        return plot->script.c_str();
    }

    int32_t dl_plot_priority(const dl_plot *plot)
    {
        return plot->plot.priority;
    }

    void dl_plot_stored(const dl_plot *plot, uint32_t stored[4])
    {
        for (std::size_t i = 0; i < 4; ++i)
            stored[i] = plot->plot.stored[i];
    }

    const char *dl_plot_journal_image(const dl_plot *plot)
    {
        return plot->journalImage.c_str();
    }

    const char *dl_plot_parent(const dl_plot *plot)
    {
        return plot->parent.c_str();
    }

    const char *dl_plot_parent_guid(const dl_plot *plot)
    {
        return plot->parentGuid.c_str();
    }

    int32_t dl_plot_entry_type(const dl_plot *plot)
    {
        return plot->plot.entryType;
    }

    uint8_t dl_plot_allow_pausing(const dl_plot *plot)
    {
        return plot->plot.allowPausing;
    }

    uint32_t dl_plot_flag_count(const dl_plot *plot)
    {
        return static_cast<uint32_t>(plot->plot.flags.size());
    }

    int32_t dl_plot_flag(const dl_plot *plot, uint32_t at, const char **name, int32_t *reward, uint32_t *journal,
                         uint8_t *ends_plot, uint8_t *multi_reward, const char **area_location_tag,
                         const char **offer_id)
    {
        if (at >= plot->plot.flags.size())
            return -1;
        const auto &flag = plot->plot.flags[at];
        const auto &text = plot->flags[at];
        *name = text.name.c_str();
        *reward = flag.reward;
        *journal = flag.journal.strref;
        *ends_plot = flag.endsPlot;
        *multi_reward = flag.multiReward;
        *area_location_tag = text.areaLocationTag.c_str();
        *offer_id = text.offerId.c_str();
        return flag.id;
    }

    uint32_t dl_plot_flag_assist_count(const dl_plot *plot, uint32_t at)
    {
        return at < plot->plot.flags.size() ? static_cast<uint32_t>(plot->plot.flags[at].assists.size()) : 0;
    }

    int dl_plot_flag_assist(const dl_plot *plot, uint32_t at, uint32_t assist, const char **tag, uint8_t *advances)
    {
        if (at >= plot->plot.flags.size() || assist >= plot->plot.flags[at].assists.size())
            return 0;
        *tag = plot->flags[at].assistTags[assist].c_str();
        *advances = plot->plot.flags[at].assists[assist].advancesPlot;
        return 1;
    }

    dl_cube *dl_cube_decode(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_cube * {
            const auto bytes = Copied(data, len);
            auto cube = core::dds::DecodeCube(bytes);
            if (!cube)
            {
                Fail("not a cube map this reads");
                return nullptr;
            }
            auto out = std::make_unique<dl_cube>();
            out->cube = std::move(*cube);
            return out.release();
        });
    }

    void dl_cube_free(dl_cube *cube)
    {
        delete cube;
    }

    uint32_t dl_cube_pictures(const dl_cube *cube)
    {
        std::size_t least = cube->cube.faces[0].size();
        for (const auto &face : cube->cube.faces)
            least = std::min(least, face.size());
        return static_cast<uint32_t>(least);
    }

    uint32_t dl_cube_picture(const dl_cube *cube, uint32_t face, uint32_t picture, const uint8_t **rgba)
    {
        *rgba = nullptr;
        if (face >= 6 || picture >= cube->cube.faces[face].size())
            return 0;
        const auto &image = cube->cube.faces[face][picture];
        *rgba = image.rgba.data();
        return image.width;
    }

    // A template's models resolved: its items read from the install, the merged tables. With `looks`, one for each of
    // the creature's equipment, each item's template is the look's `template` and the look's fields go over it: core
    // asks for an item by its equipment entry's name, which is then its place in `looks`, as two entries may share a
    // template and differ (a material scaled, CAppearance::SetSlotFromItem 0x00748DA0 takes the item object's).
    struct ItemLook
    {
        std::string item;
        dl_item_look look;
    };
    static dl_character *ResolvedOf(const dl_index *index, const core::character::Template &given,
                                    const std::vector<ItemLook> *looks = nullptr)
    {
        // The name core is given for ammunition made below, which has no template.
        static const std::string kMadeAmmo = "made ammunition";
        core::character::Template creature = given;
        std::optional<core::character::Item> madeAmmo;
        const auto fileOf = [&](const std::string &item) -> std::optional<core::gff3::File> {
            const auto *copies = index->index->Find(item + ".uti");
            const auto read = copies && !copies->empty() ? index->index->Read(copies->front()) : std::nullopt;
            return read ? core::gff3::File::Parse(*read) : std::nullopt;
        };
        const auto lookOf = [&](std::string_view item) -> const ItemLook * {
            if (!looks || item == kMadeAmmo)
                return nullptr;
            const auto at = static_cast<std::size_t>(std::stoul(std::string(item)));
            return at < looks->size() ? &(*looks)[at] : nullptr;
        };
        const core::character::ItemOfName itemOf = [&](std::string_view item) -> std::optional<core::character::Item> {
            if (item == kMadeAmmo)
                return madeAmmo;
            const ItemLook *look = lookOf(item);
            if (!look)
            {
                const auto uti = fileOf(std::string(item));
                return uti ? core::character::ItemOf(*uti) : std::nullopt;
            }
            const auto uti = fileOf(look->item);
            auto made = uti ? core::character::ItemOf(*uti) : std::nullopt;
            // Made ammunition is an item of a base item alone (CCItem::CCItem in MakeAmmunition 0x006A0750).
            if (!made && look->item.empty() && look->look.base_item > 0)
                made = core::character::Item{};
            if (!made)
                return std::nullopt;
            if (look->look.base_item > 0)
                made->baseItem = look->look.base_item;
            if (look->look.variation >= 0)
                made->variation = look->look.variation;
            if (look->look.material > 0)
                made->material = look->look.material;
            return made;
        };
        // A launcher in hand with nothing in RANGEDAMMO has ammunition made (Equipment::OnItemAdded 0x00797D10): of its
        // bitm_base Ammo base item, and its variation row's DefaultAmmoVariation, 1 where it has none (MakeAmmunition
        // 0x006A0750): the quiver on an archer's back. A world's item list has its own (paragon_core's default_ammo).
        const auto numberOf = [&](std::int32_t table, std::int32_t row, const char *column) -> std::optional<std::int32_t> {
            double number = 0;
            char text[8];
            return dl_worksheet_cell(index, table, row, column, &number, text, sizeof text) == 1
                       ? std::optional<std::int32_t>(static_cast<std::int32_t>(number))
                       : std::nullopt;
        };
        const auto inSlot = [&](std::int32_t slot) {
            return std::ranges::find_if(creature.equipment,
                                        [&](const auto &equipped) { return equipped.inventorySlot == slot; });
        };
        if (const auto main = inSlot(core::character::kInventoryMain);
            main != creature.equipment.end() && inSlot(core::character::kInventoryAmmo) == creature.equipment.end())
        {
            if (const auto launcher = itemOf(main->item))
            {
                const std::int32_t ammo = numberOf(6, launcher->baseItem, "Ammo").value_or(0);
                if (ammo > 0)
                {
                    const auto sheet = numberOf(6, launcher->baseItem, "Variation_Worksheet");
                    madeAmmo = core::character::Item{
                        .baseItem = ammo,
                        .variation =
                            (sheet ? numberOf(*sheet, launcher->variation, "DefaultAmmoVariation") : std::nullopt)
                                .value_or(1)};
                    creature.equipment.push_back({core::character::kInventoryAmmo, kMadeAmmo});
                }
            }
        }
        // A weapon's heraldry (0x00748DA0 copies the item's +0x46C into the appearance's slot): of the entry core took
        // for the slot, an off-hand item before ammunition (core's EquippedIn).
        const auto heraldryOf = [&](core::character::Slot slot) -> std::int32_t {
            const core::character::Template::Equipped *found = nullptr;
            for (const auto &equipped : creature.equipment)
                if (core::character::SlotOf(equipped.inventorySlot) == slot && itemOf(equipped.item) &&
                    (!found || equipped.inventorySlot == core::character::kInventoryOffhand))
                    found = &equipped;
            if (!found)
                return 0;
            const ItemLook *look = lookOf(found->item);
            if (look && look->look.heraldry >= 0)
                return look->look.heraldry;
            const auto uti = fileOf(look ? look->item : found->item);
            const auto item = uti ? core::templates::uti::Item::Of(*uti) : std::nullopt;
            return item ? item->Heraldry().value_or(0) : 0;
        };
        const core::character::TableOf tableOf = [&](std::int64_t table) { return MergedOf(index, table); };
        auto resolved = core::character::Resolve(creature, itemOf, tableOf);
        if (!resolved)
        {
            Fail("the template's appearance has no row of apr_base");
            return nullptr;
        }
        auto out = std::make_unique<dl_character>();
        out->appearance = creature.appearance;
        out->gender = creature.gender;
        out->model = Utf8(resolved->model);
        out->prefix = Utf8(resolved->prefix);
        out->headMorph = resolved->headMorph;
        out->neck = Utf8(resolved->head.neck);
        out->headModels[0] = Utf8(resolved->head.faceModel);
        out->headModels[1] = Utf8(resolved->head.eyesModel);
        out->headModels[2] = Utf8(resolved->head.hairModel);
        out->headModels[3] = Utf8(resolved->head.beardModel);
        out->helmet = Utf8(resolved->head.helmet);
        const auto &t = resolved->tints;
        for (const auto &[at, file] :
             {std::pair{0, &t.skin}, {1, &t.hair}, {2, &t.eyes}, {3, &t.tattoo}, {4, &t.tattooMask}, {5, &t.body},
              {6, &t.bodyMask}})
            out->tints[at] = Utf8(*file);
        for (const auto &part : resolved->body)
        {
            out->body.push_back(Utf8(part.model));
            out->slots.push_back(static_cast<std::int32_t>(part.slot));
        }
        for (const auto &weapon : resolved->weapons)
        {
            out->weapons.push_back(Utf8(weapon.model));
            out->sheathed.push_back(Utf8(weapon.sheathed));
            out->drawn.push_back(Utf8(weapon.drawn));
            out->weaponHeraldry.push_back(heraldryOf(weapon.slot));
        }
        out->character = std::move(*resolved);
        return out.release();
    }

    dl_character *dl_character_resolve(const dl_index *index, const uint8_t *utc, size_t len)
    {
        return Guard([&]() -> dl_character * {
            const auto bytes = Copied(utc, len);
            const auto file = core::gff3::File::Parse(bytes);
            if (!file)
            {
                Fail("not a GFF3 file");
                return nullptr;
            }
            const auto creature = core::character::TemplateOf(*file);
            if (!creature)
            {
                Fail("not a creature template");
                return nullptr;
            }
            return ResolvedOf(index, *creature);
        });
    }

    dl_character *dl_character_resolve_fields(const dl_index *index, const dl_character_fields *fields)
    {
        return Guard([&]() -> dl_character * {
            core::character::Template creature;
            creature.appearance = fields->appearance;
            creature.gender = static_cast<std::uint8_t>(fields->gender);
            creature.headMorph = fields->head_morph ? fields->head_morph : "";
            creature.hairColor = fields->hair_color;
            creature.skinTint = fields->skin_tint;
            creature.eyesColor = fields->eyes_color;
            creature.bodyTint = fields->body_tint;
            creature.bodyTintMask = fields->body_tint_mask;
            creature.tattooTint = fields->tattoo_tint;
            creature.tattoo = fields->tattoo;
            for (std::size_t i = 0; i < creature.headRows.size(); ++i)
                creature.headRows[i] = fields->head_rows[i];
            if (!fields->looks)
            {
                for (std::uint32_t i = 0; i < fields->equipment_count; ++i)
                    creature.equipment.push_back({fields->slots[i], fields->items[i] ? fields->items[i] : ""});
                return ResolvedOf(index, creature);
            }
            std::vector<ItemLook> looks;
            for (std::uint32_t i = 0; i < fields->equipment_count; ++i)
            {
                creature.equipment.push_back({fields->slots[i], std::to_string(i)});
                looks.push_back({fields->items[i] ? fields->items[i] : "", fields->looks[i]});
            }
            return ResolvedOf(index, creature, &looks);
        });
    }

    void dl_character_free(dl_character *character)
    {
        delete character;
    }

    int dl_character_is_parts(const dl_character *character)
    {
        return character->character.parts ? 1 : 0;
    }

    int32_t dl_character_appearance(const dl_character *character)
    {
        return character->appearance;
    }

    const char *dl_character_model(const dl_character *character)
    {
        return character->model.c_str();
    }

    const char *dl_character_prefix(const dl_character *character)
    {
        return character->prefix.c_str();
    }

    const char *dl_character_head_morph(const dl_character *character)
    {
        return character->headMorph.c_str();
    }

    uint32_t dl_character_body_count(const dl_character *character)
    {
        return static_cast<uint32_t>(character->body.size());
    }

    const char *dl_character_body_model(const dl_character *character, uint32_t at)
    {
        return at < character->body.size() ? character->body[at].c_str() : "";
    }

    int32_t dl_character_body_slot(const dl_character *character, uint32_t at)
    {
        return at < character->slots.size() ? character->slots[at] : -1;
    }

    int dl_character_body_item(const dl_character *character, uint32_t at, int32_t *material, int32_t *tint_override)
    {
        if (at >= character->character.body.size() || !character->character.body[at].item)
            return 0;
        const auto &item = *character->character.body[at].item;
        *material = item.material;
        *tint_override = item.tintOverride;
        return 1;
    }

    int dl_character_helmet_item(const dl_character *character, int32_t *material, int32_t *tint_override)
    {
        const auto &item = character->character.head.helmetItem;
        if (!item)
            return 0;
        *material = item->material;
        *tint_override = item->tintOverride;
        return 1;
    }

    int dl_character_weapon_item(const dl_character *character, uint32_t at, int32_t *material,
                                 int32_t *tint_override)
    {
        if (at >= character->character.weapons.size())
            return 0;
        const auto &item = character->character.weapons[at].item;
        *material = item.material;
        *tint_override = item.tintOverride;
        return 1;
    }

    int32_t dl_character_weapon_slot(const dl_character *character, uint32_t at)
    {
        return at < character->character.weapons.size() ? static_cast<int32_t>(character->character.weapons[at].slot) : -1;
    }

    int32_t dl_character_weapon_heraldry(const dl_character *character, uint32_t at)
    {
        return at < character->weaponHeraldry.size() ? character->weaponHeraldry[at] : 0;
    }

    const char *dl_character_head_model(const dl_character *character, uint32_t part)
    {
        return part < 4 ? character->headModels[part].c_str() : "";
    }

    const char *dl_character_neck(const dl_character *character)
    {
        return character->neck.c_str();
    }

    const char *dl_character_helmet(const dl_character *character)
    {
        return character->helmet.c_str();
    }

    const char *dl_character_tint(const dl_character *character, uint32_t which)
    {
        return which < 7 ? character->tints[which].c_str() : "";
    }

    uint32_t dl_character_head_flags(const dl_character *character)
    {
        const auto &h = character->character.head;
        return (h.fullFace ? 1U : 0U) | (h.face ? 2U : 0U) | (h.hair ? 4U : 0U) | (h.beard ? 8U : 0U) |
               (h.lashes ? 16U : 0U);
    }

    uint32_t dl_character_weapon_count(const dl_character *character)
    {
        return static_cast<uint32_t>(character->weapons.size());
    }

    const char *dl_character_weapon_model(const dl_character *character, uint32_t at)
    {
        return at < character->weapons.size() ? character->weapons[at].c_str() : "";
    }

    const char *dl_character_weapon_sheathed(const dl_character *character, uint32_t at)
    {
        return at < character->sheathed.size() ? character->sheathed[at].c_str() : "";
    }

    const char *dl_character_weapon_drawn(const dl_character *character, uint32_t at)
    {
        return at < character->drawn.size() ? character->drawn[at].c_str() : "";
    }

    float dl_character_weapon_offset(const dl_character *character, uint32_t at, uint32_t *where)
    {
        *where = 0;
        if (at >= character->character.weapons.size())
            return 0;
        const auto &w = character->character.weapons[at];
        *where = (w.sheathedOffset ? 1U : 0U) | (w.drawnOffset ? 2U : 0U);
        return w.offset;
    }

    int dl_worksheet_cell(const dl_index *index, int32_t worksheet, int32_t row, const char *column, double *number,
                          char *text, size_t capacity)
    {
        return Guard([&]() -> int {
            const auto kind =
                dl_worksheet_cell_hashed(index, worksheet, row, core::GdaColumnHash(column), number, text, capacity);
            if (kind == 0 && MergedOf(index, worksheet) != nullptr)
                Fail("worksheet " + std::to_string(worksheet) + " has no column " + column + " or no row " +
                     std::to_string(row));
            return kind;
        });
    }

    // -- A merged table's shape and a cell by its column's hash: the merged table kept on the index.

    uint32_t dl_gda_column_hash(const char *name)
    {
        return core::GdaColumnHash(name);
    }

    const char *dl_effect_type_name(int32_t type)
    {
        // A name is a literal of the generated header, so its view ends in a NUL.
        const auto name = dao::script::Name(static_cast<dao::script::EffectType>(type));
        return name.empty() ? "" : name.data();
    }

    int64_t dl_worksheet_rows(const dl_index *index, int32_t worksheet, int32_t *ids, size_t capacity)
    {
        return Guard([&]() -> int64_t {
            const auto *merged = MergedOf(index, worksheet);
            if (merged == nullptr)
            {
                Fail("m2da_base names no worksheet " + std::to_string(worksheet));
                return -1;
            }
            // The engine's merged table is one row vector sorted by ID (DAOLib dev/FILES.md:96), and a row index (the
            // interface's Get2DAValueByRowIndex*, the scripts' GetM2DARowIdFromRowIndex) is a place in it; core's
            // Merged keeps the parts' own order, so the taken rows are sorted here (#160).
            std::vector<int32_t> taken;
            for (const auto &r : merged->rows)
                if (r.taken && r.id)
                    taken.push_back(static_cast<int32_t>(*r.id));
            std::sort(taken.begin(), taken.end());
            for (size_t i = 0; i < taken.size() && i < capacity; ++i)
                ids[i] = taken[i];
            return static_cast<int64_t>(taken.size());
        });
    }

    int64_t dl_worksheet_columns(const dl_index *index, int32_t worksheet, uint32_t *hashes, size_t capacity)
    {
        return Guard([&]() -> int64_t {
            const auto *merged = MergedOf(index, worksheet);
            if (merged == nullptr)
            {
                Fail("m2da_base names no worksheet " + std::to_string(worksheet));
                return -1;
            }
            for (size_t i = 0; i < merged->columns.size() && i < capacity; ++i)
                hashes[i] = merged->columns[i].hash;
            return static_cast<int64_t>(merged->columns.size());
        });
    }

    int64_t dl_worksheet_column_types(const dl_index *index, const char *file, uint32_t *hashes, int32_t *types,
                                      size_t capacity)
    {
        return Guard([&]() -> int64_t {
            const auto table = index->index->Table(file);
            if (table == nullptr)
            {
                Fail(std::string("no table file ") + file);
                return -1;
            }
            const auto &columns = table->Columns();
            for (size_t i = 0; i < columns.size() && i < capacity; ++i)
            {
                hashes[i] = columns[i].hash;
                types[i] = columns[i].type ? static_cast<int32_t>(*columns[i].type) : -1;
            }
            return static_cast<int64_t>(columns.size());
        });
    }

    int dl_worksheet_cell_hashed(const dl_index *index, int32_t worksheet, int32_t row, uint32_t column,
                                 double *number, char *text, size_t capacity)
    {
        return Guard([&]() -> int {
            const auto *merged = MergedOf(index, worksheet);
            if (merged == nullptr)
            {
                Fail("m2da_base names no worksheet " + std::to_string(worksheet));
                return 0;
            }
            // The taken row by its ID and the column by its hash, both kept on the merged table (DAOLib #274).
            const auto *taken = core::m2da::Taken(*merged, row);
            if (taken == nullptr)
            {
                Fail("worksheet " + std::to_string(worksheet) + " has no row " + std::to_string(row));
                return 0;
            }
            if (const auto *cell = core::m2da::CellOf(*merged, *taken, column))
                return WriteCell(*cell, number, text, capacity);
            Fail("worksheet " + std::to_string(worksheet) + " has no column of hash " + std::to_string(column));
            return 0;
        });
    }

    int dl_worksheet_cell_is_float(const dl_index *index, int32_t worksheet, int32_t row, uint32_t column)
    {
        return Guard([&]() -> int {
            const auto *merged = MergedOf(index, worksheet);
            const auto *taken = merged ? core::m2da::Taken(*merged, row) : nullptr;
            const auto *cell = taken ? core::m2da::CellOf(*merged, *taken, column) : nullptr;
            return cell && std::holds_alternative<double>(*cell) ? 1 : 0;
        });
    }

    // -- A row read whole: the row by its ID from the lookups core keeps on the table (DAOLib #274), every cell at
    // once, so a caller that wants several of a row's cells asks once.

    dl_row *dl_table_row(const dl_index *index, const char *table, int32_t id)
    {
        return Guard([&]() -> ::dl_row * {
            const auto gda = index->index->Table(table);
            if (!gda || !gda->ColumnOf("ID"))
            {
                Fail(std::string("no table ") + table + " with an ID column");
                return nullptr;
            }
            const auto *row = gda->Row(id);
            if (!row)
            {
                Fail(std::string(table) + " has no row " + std::to_string(id));
                return nullptr;
            }
            return new ::dl_row(gda->Columns(), *row);
        });
    }

    dl_row *dl_worksheet_row(const dl_index *index, int32_t worksheet, int32_t id)
    {
        return Guard([&]() -> ::dl_row * {
            const auto *merged = MergedOf(index, worksheet);
            if (merged == nullptr)
            {
                Fail("m2da_base names no worksheet " + std::to_string(worksheet));
                return nullptr;
            }
            const auto *taken = core::m2da::Taken(*merged, id);
            if (taken == nullptr)
            {
                Fail("worksheet " + std::to_string(worksheet) + " has no row " + std::to_string(id));
                return nullptr;
            }
            return new ::dl_row(merged->columns, taken->cells);
        });
    }

    size_t dl_row_count(const dl_row *row)
    {
        return row->cells.size();
    }

    int dl_row_cell(const dl_row *row, size_t at, uint32_t *hash, double *number, const char **text)
    {
        if (at >= row->cells.size())
            return 0;
        const auto &c = row->cells[at];
        *hash = c.hash;
        *number = c.number;
        *text = c.text.c_str();
        return c.kind;
    }

    void dl_row_free(dl_row *row)
    {
        delete row;
    }

    // -- Morphs

    // A morph handed out: its strings in UTF-8, in the core's order.
    static dl_morph *MorphOut(core::morph::Morph morph)
    {
        auto out = std::make_unique<dl_morph>();
        out->morph = std::move(morph);
        for (const auto &p : out->morph.parts)
            out->parts.push_back(Utf8(p));
        for (const auto &n : out->morph.nodes)
        {
            out->names.push_back(Utf8(n.name));
            dl_morph::Strings s;
            for (const auto &t : n.textures)
            {
                s.texture_names.push_back(Utf8(t.name));
                s.textures.push_back(Utf8(t.texture));
            }
            for (const auto &v : n.vectors)
                s.vector_names.push_back(Utf8(v.name));
            for (const auto &f : n.floats)
                s.float_names.push_back(Utf8(f.name));
            out->strings.push_back(std::move(s));
        }
        for (const auto &t : out->morph.tints)
            out->tints.push_back(Utf8(t));
        return out.release();
    }

    dl_morph *dl_morph_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_morph * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "morph"))
                return nullptr;
            auto morph = core::morph::MorphOf(*parsed.file);
            if (!morph)
            {
                Fail("not a morph");
                return nullptr;
            }
            return MorphOut(std::move(*morph));
        });
    }

    dl_morph *dl_head_compose(const dl_index *index, const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_morph * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "head preset"))
                return nullptr;
            const auto preset = core::preset::PresetOf(*parsed.file);
            if (!preset)
            {
                Fail("not a head preset");
                return nullptr;
            }
            const core::preset::MeshOfModel meshOf = [&](std::wstring_view model) { return HeadMeshOf(index, model); };
            return MorphOut(core::preset::ComposeHead(*preset, meshOf));
        });
    }

    dl_head_preset *dl_head_preset_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_head_preset * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "head preset"))
                return nullptr;
            auto preset = core::preset::PresetOf(*parsed.file);
            if (!preset)
            {
                Fail("not a head preset");
                return nullptr;
            }
            auto out = std::make_unique<dl_head_preset>();
            out->preset = std::move(*preset);
            return out.release();
        });
    }

    void dl_head_preset_free(dl_head_preset *preset)
    {
        delete preset;
    }

    uint32_t dl_head_preset_model_count(const dl_head_preset *preset)
    {
        return static_cast<uint32_t>(preset->preset.models.size());
    }

    const char *dl_head_preset_model(dl_head_preset *preset, uint32_t at, float *weight)
    {
        if (at >= preset->preset.models.size())
            return "";
        if (weight)
            *weight = preset->preset.models[at].weight;
        preset->models.resize(preset->preset.models.size());
        preset->models[at] = Utf8(preset->preset.models[at].model);
        return preset->models[at].c_str();
    }

    void dl_head_preset_set_model(dl_head_preset *preset, const char *model, float weight)
    {
        const std::wstring name = Wide(model);
        auto &models = preset->preset.models;
        const auto same = [&](const core::preset::ModelWeight &m) {
            return m.model.size() == name.size() && std::equal(m.model.begin(), m.model.end(), name.begin(),
                                                               [](wchar_t a, wchar_t b) {
                                                                   return std::towlower(a) == std::towlower(b);
                                                               });
        };
        std::erase_if(models, same);
        if (std::abs(weight) > 0.001f)
            models.push_back({.model = name, .weight = weight});
    }

    void dl_head_preset_set_part(dl_head_preset *preset, uint32_t slot, const char *model)
    {
        auto &parts = preset->preset.parts;
        if (parts.size() <= slot)
            parts.resize(slot + 1);
        parts[slot] = Wide(model);
    }

    void dl_head_preset_set_tint(dl_head_preset *preset, uint32_t slot, const char *tint)
    {
        auto &tints = preset->preset.tints;
        if (tints.size() <= slot)
            tints.resize(slot + 1);
        tints[slot] = Wide(tint);
    }

    void dl_head_preset_set_value(dl_head_preset *preset, const char *node, const char *parameter, int32_t index,
                                  float value)
    {
        const std::wstring n = Wide(node), p = Wide(parameter);
        auto &values = preset->preset.values;
        const auto found = std::ranges::find_if(values, [&](const core::preset::MaterialValue &v) {
            return v.node == n && v.parameter == p && v.index == index;
        });
        if (found != values.end())
            found->value = value;
        else
            values.push_back({.node = n, .parameter = p, .index = index, .value = value});
    }

    void dl_head_preset_set_texture(dl_head_preset *preset, const char *node, const char *parameter,
                                    const char *texture)
    {
        const std::wstring n = Wide(node), p = Wide(parameter);
        auto &textures = preset->preset.textures;
        const auto found = std::ranges::find_if(
            textures, [&](const core::preset::Texture &t) { return t.node == n && t.parameter == p; });
        if (found != textures.end())
            found->texture = Wide(texture);
        else
            textures.push_back({.node = n, .parameter = p, .texture = Wide(texture)});
    }

    dl_morph *dl_head_preset_compose(const dl_index *index, const dl_head_preset *preset)
    {
        return Guard([&]() -> dl_morph * {
            const core::preset::MeshOfModel meshOf = [&](std::wstring_view model) { return HeadMeshOf(index, model); };
            return MorphOut(core::preset::ComposeHead(preset->preset, meshOf));
        });
    }

    dl_bytes *dl_morph_write(const dl_morph *morph, const char *name, const uint8_t *base, size_t len)
    {
        return Guard([&]() -> dl_bytes * {
            Parsed parsed;
            if (!parsed.Parse(base, len, "morph"))
                return nullptr;
            core::morph::Morph named = morph->morph;
            named.name = Wide(name);
            auto bytes = core::morph::Write(*parsed.file, named);
            if (!bytes)
            {
                Fail("not a morph to write over");
                return nullptr;
            }
            return new dl_bytes{std::move(*bytes)};
        });
    }

    void dl_morph_free(dl_morph *morph)
    {
        delete morph;
    }

    dl_morph_config *dl_morph_config_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_morph_config * {
            auto out = std::make_unique<dl_morph_config>();
            out->config = core::preset::ReadMorphConfig(std::string_view(reinterpret_cast<const char *>(data), len));
            if (out->config.lists.empty())
            {
                Fail("no <morph_config> in the text");
                return nullptr;
            }
            return out.release();
        });
    }

    void dl_morph_config_free(dl_morph_config *config)
    {
        delete config;
    }

    int64_t dl_morph_config_entry(const dl_morph_config *config, const char *kind, int32_t race_gender, uint32_t at,
                                  char *name, size_t capacity)
    {
        return Guard([&]() -> int64_t {
            // "hair_cuts" is the Hair slider's choices' cuts, "0" to "4", in the order "hairs" gives them.
            const bool cuts = std::string_view(kind) == "hair_cuts";
            const std::string_view wanted = cuts ? std::string_view("hairs") : std::string_view(kind);
            const auto *list = config->config.Find(wanted);
            if (!list && race_gender >= 0 && race_gender <= 5)
                list = config->config.Find(wanted, static_cast<core::preset::RaceGender>(race_gender));
            if (!list)
                return -1;
            std::vector<std::string> names;
            if (cuts)
                for (const auto &choice : core::preset::HairChoices(*list))
                    names.push_back(std::to_string(choice.cut));
            else if (wanted == "hairs")
                for (const auto &choice : core::preset::HairChoices(*list))
                    names.push_back(choice.name);
            else
                for (const auto &resource : list->resources)
                    names.push_back(resource.name);
            if (at < names.size() && capacity)
            {
                const auto k = std::min(names[at].size(), capacity - 1);
                std::memcpy(name, names[at].data(), k);
                name[k] = '\0';
            }
            return static_cast<int64_t>(names.size());
        });
    }

    uint32_t dl_morph_tint_count(const dl_morph *morph)
    {
        return static_cast<uint32_t>(morph->tints.size());
    }

    const char *dl_morph_tint(const dl_morph *morph, uint32_t at)
    {
        return at < morph->tints.size() ? morph->tints[at].c_str() : "";
    }

    uint32_t dl_morph_part_count(const dl_morph *morph)
    {
        return static_cast<uint32_t>(morph->parts.size());
    }

    const char *dl_morph_part(const dl_morph *morph, uint32_t at)
    {
        return at < morph->parts.size() ? morph->parts[at].c_str() : "";
    }

    uint32_t dl_morph_node_count(const dl_morph *morph)
    {
        return static_cast<uint32_t>(morph->names.size());
    }

    const char *dl_morph_node_name(const dl_morph *morph, uint32_t at)
    {
        return at < morph->names.size() ? morph->names[at].c_str() : "";
    }

    int dl_morph_node_position(const dl_morph *morph, uint32_t at, float out[3])
    {
        if (at >= morph->morph.nodes.size())
            return 0;
        std::memcpy(out, morph->morph.nodes[at].position.data(), 3 * sizeof(float));
        return 1;
    }

    uint32_t dl_morph_node_places(const dl_morph *morph, uint32_t at, const float **out)
    {
        *out = nullptr;
        if (at >= morph->morph.nodes.size())
            return 0;
        const auto &places = morph->morph.nodes[at].places;
        *out = places.empty() ? nullptr : places.front().data();
        return static_cast<uint32_t>(places.size());
    }

    uint32_t dl_morph_node_texture_count(const dl_morph *morph, uint32_t at)
    {
        return at < morph->strings.size() ? static_cast<uint32_t>(morph->strings[at].textures.size()) : 0;
    }

    const char *dl_morph_node_texture_name(const dl_morph *morph, uint32_t at, uint32_t i)
    {
        return i < dl_morph_node_texture_count(morph, at) ? morph->strings[at].texture_names[i].c_str() : "";
    }

    const char *dl_morph_node_texture(const dl_morph *morph, uint32_t at, uint32_t i)
    {
        return i < dl_morph_node_texture_count(morph, at) ? morph->strings[at].textures[i].c_str() : "";
    }

    uint32_t dl_morph_node_vector_count(const dl_morph *morph, uint32_t at)
    {
        return at < morph->strings.size() ? static_cast<uint32_t>(morph->strings[at].vector_names.size()) : 0;
    }

    const char *dl_morph_node_vector_name(const dl_morph *morph, uint32_t at, uint32_t i)
    {
        return i < dl_morph_node_vector_count(morph, at) ? morph->strings[at].vector_names[i].c_str() : "";
    }

    uint32_t dl_morph_node_vector(const dl_morph *morph, uint32_t at, uint32_t i, const float **out)
    {
        *out = nullptr;
        if (i >= dl_morph_node_vector_count(morph, at))
            return 0;
        const auto &values = morph->morph.nodes[at].vectors[i].values;
        *out = values.empty() ? nullptr : values.front().data();
        return static_cast<uint32_t>(values.size());
    }

    uint32_t dl_morph_node_float_count(const dl_morph *morph, uint32_t at)
    {
        return at < morph->strings.size() ? static_cast<uint32_t>(morph->strings[at].float_names.size()) : 0;
    }

    const char *dl_morph_node_float_name(const dl_morph *morph, uint32_t at, uint32_t i)
    {
        return i < dl_morph_node_float_count(morph, at) ? morph->strings[at].float_names[i].c_str() : "";
    }

    float dl_morph_node_float(const dl_morph *morph, uint32_t at, uint32_t i)
    {
        return i < dl_morph_node_float_count(morph, at) ? morph->morph.nodes[at].floats[i].value : 0.0f;
    }

    int32_t dl_character_gender(const dl_character *character)
    {
        return character->gender;
    }

    int dl_anim_clip_in_tree(const dl_index *index, const char *tree, int32_t animation, char *out, size_t capacity)
    {
        return Guard([&]() -> int {
            const auto *animations = MergedOf(index, 0);
            const core::anb::Tree *found = TreeNamed(index, tree);
            if (animations == nullptr || found == nullptr)
                return 0;
            const core::anb::Tree *trees[] = {found};
            const auto clip = core::anb::ClipOf(*animations, animation, trees, false);
            if (!clip || clip->node == nullptr || clip->node->file.empty())
                return 0;
            const auto file = Utf8(clip->node->file);
            if (file.size() + 1 > capacity)
                return 0;
            std::memcpy(out, file.c_str(), file.size() + 1);
            return 1;
        });
    }

    int dl_tree_node_clip(const dl_index *index, const char *tree, const char *node, char *out, size_t capacity)
    {
        return Guard([&]() -> int {
            const core::anb::Tree *found = TreeNamed(index, tree);
            if (found == nullptr)
                return 0;
            const std::string name(node);
            const auto *n = found->Find(std::wstring(name.begin(), name.end()));
            if (n == nullptr || n->file.empty())
                return 0;
            const auto file = Utf8(n->file);
            if (file.size() + 1 > capacity)
                return 0;
            std::memcpy(out, file.c_str(), file.size() + 1);
            return 1;
        });
    }

    // The trees of an appearance's row as a creature plays from them, in the order they are looked in, the combat
    // trees first where `combat`.
    extern "C++" static std::vector<const core::anb::Tree *> AnimTreesOf(const dl_index *index,
                                                                         const core::m2da::Merged *appearances,
                                                                         int32_t appearance, int32_t gender,
                                                                         bool combat)
    {
        std::vector<const core::anb::Tree *> trees;
        static const char *const kExploring[] = {"OverrideTree", "AmbientOverride", "ModelTree", "MovementTree",
                                                 "OverlayTree", "CombatModelTree", "CombatMoveTree"};
        static const char *const kFighting[] = {"OverrideTree", "CombatModelTree", "CombatMoveTree", "ModelTree",
                                                "MovementTree", "OverlayTree", "AmbientOverride"};
        for (const auto *column : combat ? kFighting : kExploring)
        {
            const auto name = MergedText(appearances, appearance, column);
            if (name.empty())
                continue;
            const core::anb::Tree *tree = nullptr;
            if (gender == 2)
                tree = TreeNamed(index, Utf8(core::anb::FemaleTree(std::wstring(name.begin(), name.end()))));
            if (tree == nullptr)
                tree = TreeNamed(index, name);
            if (tree != nullptr)
                trees.push_back(tree);
        }
        return trees;
    }

    // The clip `CCObject::Play` (0x0069B3D0) shows for a row asked of a creature: the row's own node in its trees
    // (HasAnimation 0x00694E70), else, once, its Replacement's (GetAnimReplacement 0x005CA6E0, the row masked to 16 bits
    // first) where the trees have that; the replacement's own Replacement is not followed. `own` stops at the first.
    extern "C++" static std::optional<core::anb::Clip> PlayClipOf(const core::m2da::Merged &animations, int64_t animation,
                                                     std::span<const core::anb::Tree *const> trees, bool own)
    {
        if (auto clip = core::anb::ClipOf(animations, animation, trees, false))
            return clip;
        if (own)
            return std::nullopt;
        const auto *row = core::m2da::Taken(animations, animation & 0xffff);
        if (row == nullptr)
            return std::nullopt;
        const auto *cell = core::m2da::CellOf(animations, *row, "Replacement");
        const auto *replacement = cell != nullptr ? std::get_if<std::int64_t>(cell) : nullptr;
        if (replacement == nullptr || *replacement == 0)
            return std::nullopt;
        return core::anb::ClipOf(animations, *replacement, trees, false);
    }

    // An animation's clip as a creature's trees give it, the combat trees first where `combat`.
    static int AnimClipOf(const dl_index *index, int32_t appearance, int32_t gender, int32_t animation, bool combat,
                          char *out, size_t capacity, bool own = false)
    {
        return Guard([&]() -> int {
            const auto *appearances = MergedOf(index, 2);
            const auto *animations = MergedOf(index, 0);
            if (appearances == nullptr || animations == nullptr)
            {
                Fail("no apr_base or animation tables");
                return 0;
            }
            const auto trees = AnimTreesOf(index, appearances, appearance, gender, combat);
            const auto clip = PlayClipOf(*animations, animation, trees, own);
            if (!clip || clip->node == nullptr || clip->node->file.empty())
                return 0;
            const auto file = Utf8(clip->node->file);
            if (file.size() + 1 > capacity)
                return 0;
            std::memcpy(out, file.c_str(), file.size() + 1);
            return 1;
        });
    }

    int dl_anim_clip(const dl_index *index, int32_t appearance, int32_t gender, int32_t animation, char *out,
                     size_t capacity)
    {
        return AnimClipOf(index, appearance, gender, animation, false, out, capacity);
    }

    int dl_anim_clip_exact(const dl_index *index, int32_t appearance, int32_t gender, int32_t animation, char *out,
                           size_t capacity)
    {
        return AnimClipOf(index, appearance, gender, animation, false, out, capacity, true);
    }

    int dl_anim_clip_combat(const dl_index *index, int32_t appearance, int32_t gender, int32_t animation, char *out,
                            size_t capacity)
    {
        return AnimClipOf(index, appearance, gender, animation, true, out, capacity);
    }

    int dl_anim_clip_loops(const dl_index *index, int32_t appearance, int32_t gender, int32_t animation)
    {
        return Guard([&]() -> int {
            const auto *appearances = MergedOf(index, 2);
            const auto *animations = MergedOf(index, 0);
            if (appearances == nullptr || animations == nullptr)
                return -2;
            const auto trees = AnimTreesOf(index, appearances, appearance, gender, false);
            if (trees.empty())
                return -2;
            const auto clip = PlayClipOf(*animations, animation, trees, false);
            return clip && clip->node != nullptr ? static_cast<int>(clip->node->flags) : -1;
        });
    }

    int dl_anim_clip_loops_in_tree(const dl_index *index, const char *tree, int32_t animation)
    {
        return Guard([&]() -> int {
            const auto *animations = MergedOf(index, 0);
            const core::anb::Tree *found = TreeNamed(index, tree);
            if (animations == nullptr || found == nullptr)
                return -1;
            const core::anb::Tree *trees[] = {found};
            const auto clip = core::anb::ClipOf(*animations, animation, trees, false);
            return clip && clip->node != nullptr ? static_cast<int>(clip->node->flags) : std::numeric_limits<int>::min();
        });
    }

    int dl_model_takes_appearance(const dl_index *index, int32_t first, int32_t target)
    {
        return Guard([&]() -> int {
            const auto *appearances = MergedOf(index, 2);
            if (appearances == nullptr || core::m2da::Taken(*appearances, first) == nullptr ||
                core::m2da::Taken(*appearances, target) == nullptr)
                return -1;
            const auto type = [&](int32_t row) {
                const auto text = MergedText(appearances, row, "ModelType");
                return std::wstring(text.begin(), text.end());
            };
            // A first row of no kind (an empty or unknown ModelType) gets no animation base (AnimBase::Create 0x00A61770 of
            // kind 0 is null), and SETAPPEARANCETYPE tests only a creature that has one.
            const auto mask = core::character::KindMask(type(first));
            if (mask == 0)
                return -1;
            return core::character::CanTakeAppearance(mask, type(target)) ? 1 : 0;
        });
    }

    // -- Visual effects (core's effect::RowOf and EffectOf) and a clip's events (clip::EventsOf)

    int dl_effect_row_of(const dl_index *index, int64_t id, dl_effect_row *out)
    {
        return Guard([&]() -> int {
            const auto *effects = MergedOf(index, 8);
            if (effects == nullptr)
            {
                Fail("no visual effects table (8)");
                return 0;
            }
            const auto row = core::effect::RowOf(*effects, id);
            if (!row)
            {
                Fail("the visual effects table has no row " + std::to_string(id));
                return 0;
            }
            *out = dl_effect_row{};
            const auto put = [](char *to, std::size_t capacity, std::wstring_view text) {
                const auto utf8 = Utf8(text);
                const auto n = std::min(utf8.size(), capacity - 1);
                std::memcpy(to, utf8.data(), n);
                to[n] = '\0';
            };
            out->id = row->id;
            put(out->label, sizeof out->label, row->label);
            put(out->type, sizeof out->type, row->type);
            // The model the engine takes for no owner size (core's ModelFor: ModelName was never read,
            // DAOLib #193); a creature's own is chosen by size from the sizes below.
            if (const auto chosen = row->ModelFor(0.0F))
                put(out->model, sizeof out->model, chosen->model.model);
            put(out->tree, sizeof out->tree, row->tree);
            out->crust = row->crust ? 1 : 0;
            out->fixed_orientation = row->fixedOrientation ? 1 : 0;
            out->align_to_ground = row->alignToGround ? 1 : 0;
            out->pause_animate = row->pauseAnimate ? 1 : 0;
            put(out->sound_impact, sizeof out->sound_impact, row->impact.name);
            put(out->sound_duration, sizeof out->sound_duration, row->duration.name);
            put(out->sound_cessation, sizeof out->sound_cessation, row->cessation.name);
            for (const auto &sized : row->sizes)
            {
                if (out->model_count == 3)
                    break;
                put(out->models[out->model_count], sizeof out->models[0], sized.model);
                out->sizes[out->model_count] = sized.size;
                ++out->model_count;
            }
            put(out->tint, sizeof out->tint, row->tint);
            out->show_in_paper_doll = row->showInPaperDoll ? 1 : 0;
            return 1;
        });
    }

    dl_effect *dl_effect_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_effect * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "effect model"))
                return nullptr;
            auto effect = core::effect::EffectOf(*parsed.file);
            if (!effect)
            {
                Fail("not a model hierarchy");
                return nullptr;
            }
            auto out = std::make_unique<dl_effect>();
            out->effect = std::move(*effect);
            if (out->effect.remoteMaterial)
                out->remoteDecal = Utf8(out->effect.remoteMaterial->decal);
            for (const auto &item : out->effect.items)
            {
                out->names.push_back(Utf8(item.node.name));
                out->kinds.push_back(item.node.kind);
                auto &names = out->exports.emplace_back();
                for (const auto &e : item.node.exports)
                    names.push_back(Utf8(e.name));
                auto &texts = out->texts.emplace_back();
                if (item.emitter)
                {
                    texts[0] = Utf8(item.emitter->material);
                    texts[1] = Utf8(item.emitter->materialLibrary);
                    texts[2] = Utf8(item.emitter->meshParticleModel);
                    texts[3] = Utf8(item.emitter->userParamName);
                    texts[4] = Utf8(item.emitter->targetName);
                    if (item.emitter->splat)
                        texts[5] = Utf8(item.emitter->splat->material);
                }
            }
            return out.release();
        });
    }

    void dl_effect_free(dl_effect *effect)
    {
        delete effect;
    }

    float dl_effect_presimulate_time(const dl_effect *effect)
    {
        return effect->effect.presimulateTime;
    }

    int dl_effect_remote_material(const dl_effect *effect, float tint[4], float *falloff, int32_t *invert,
                                  float *alpha)
    {
        const auto &remote = effect->effect.remoteMaterial;
        if (!remote)
            return 0;
        std::memcpy(tint, remote->tint.data(), sizeof(float) * 4);
        *falloff = remote->fresnelFalloff;
        *invert = remote->invertFresnel ? 1 : 0;
        *alpha = remote->alpha;
        return 1;
    }

    const char *dl_effect_remote_decal(const dl_effect *effect)
    {
        return effect->remoteDecal.c_str();
    }

    uint32_t dl_effect_item_count(const dl_effect *effect)
    {
        return static_cast<uint32_t>(effect->effect.items.size());
    }

    int dl_effect_item_at(const dl_effect *effect, uint32_t item, dl_effect_item *out)
    {
        if (item >= effect->effect.items.size())
            return 0;
        const auto &it = effect->effect.items[item];
        *out = dl_effect_item{};
        out->parent = it.node.parent;
        std::memcpy(out->translation, it.node.translation.data(), sizeof out->translation);
        std::memcpy(out->rotation, it.node.rotation.data(), sizeof out->rotation);
        out->scale = it.node.scale.value_or(1.0f);
        out->crust_hook = it.node.crustHook ? static_cast<int32_t>(*it.node.crustHook) : -1;
        out->has_emitter = it.emitter ? 1 : 0;
        out->has_light = it.light ? 1 : 0;
        out->export_count = static_cast<uint32_t>(it.node.exports.size());
        return 1;
    }

    const char *dl_effect_item_name(const dl_effect *effect, uint32_t item)
    {
        return item < effect->names.size() ? effect->names[item].c_str() : "";
    }

    const char *dl_effect_item_kind(const dl_effect *effect, uint32_t item)
    {
        return item < effect->kinds.size() ? effect->kinds[item].c_str() : "";
    }

    const char *dl_effect_export_name(const dl_effect *effect, uint32_t item, uint32_t at)
    {
        if (item >= effect->exports.size() || at >= effect->exports[item].size())
            return "";
        return effect->exports[item][at].c_str();
    }

    uint32_t dl_effect_export_parameter(const dl_effect *effect, uint32_t item, uint32_t at)
    {
        if (item >= effect->effect.items.size() || at >= effect->effect.items[item].node.exports.size())
            return 0;
        return effect->effect.items[item].node.exports[at].variableType;
    }

    int dl_effect_emitter(const dl_effect *effect, uint32_t item, dl_emitter *out)
    {
        if (item >= effect->effect.items.size() || !effect->effect.items[item].emitter)
            return 0;
        const auto &e = *effect->effect.items[item].emitter;
        *out = dl_emitter{};
        out->type = e.type;
        out->birth_rate = e.birthRate;
        out->birth_rate_range = e.birthRateRange;
        out->life = e.life;
        out->life_range = e.lifeRange;
        out->scale_range = e.scaleRange;
        out->initial_speed = e.initialSpeed;
        out->initial_speed_range = e.initialSpeedRange;
        out->acceleration = e.acceleration;
        out->initial_rotation = e.initialRotation;
        out->initial_rotation_range = e.initialRotationRange;
        out->initial_rotation_speed = e.initialRotationSpeed;
        out->initial_rotation_speed_range = e.initialRotationSpeedRange;
        out->rotational_acceleration = e.rotationalAcceleration;
        out->inv_movement_spread_update_delay = e.invMovementSpreadUpdateDelay;
        out->spawn_spread_x = e.spawnSpreadX;
        out->spawn_spread_y = e.spawnSpreadY;
        out->movement_spread_x = e.movementSpreadX;
        out->movement_spread_y = e.movementSpreadY;
        out->gravity_multiplier = e.gravityMultiplier;
        std::memcpy(out->world_axis_acceleration, e.worldAxisAcceleration.data(), sizeof(float) * 3);
        out->object_space_acceleration = e.objectSpaceAcceleration ? 1 : 0;
        out->birth_rate_per_meter = e.birthRateInParticlesPerMeter ? 1 : 0;
        out->link_particles_together = e.linkParticlesTogether ? 1 : 0;
        out->update_only_when_visible = e.updateOnlyWhenVisible ? 1 : 0;
        out->inherit_velocity_instead_of_pos = e.inheritVelocityInsteadOfPos ? 1 : 0;
        out->orientation_behavior = e.orientationBehavior;
        out->particle_inheritance = e.particleInheritance;
        out->flipbook_type = e.flipbookType;
        out->flipbook_frames_per_second = e.flipbookFramesPerSecond;
        out->flipbook_rows = e.flipbookRows;
        out->flipbook_columns = e.flipbookColumns;
        out->flipbook_random_start_frame = e.flipbookRandomStartFrame ? 1 : 0;
        out->target_attraction = e.targetAttraction;
        out->target_radius = e.targetRadius;
        out->kill_particle_when_target_hit = e.killParticleWhenTargetHit ? 1 : 0;
        out->has_mesh_particle = e.meshParticleModel.empty() ? 0 : 1;
        std::memcpy(out->age_map_colour_multiplier, e.ageMapColourMultiplier.data(), sizeof(float) * 4);
        out->age_map_scale_x_multiplier = e.ageMapScaleXMultiplier;
        out->age_map_scale_y_multiplier = e.ageMapScaleYMultiplier;
        out->age_key_count = static_cast<uint32_t>(e.ageMap.size());
        out->uv_distribution_size = e.uvDistributionSize;
        out->lod = e.lod;
        out->use_variation_tint = e.useVariationTint ? 1 : 0;
        for (const auto &a : e.attachments)
            if (a.type == 1 || a.type == 4)
            {
                out->attach_type = static_cast<int32_t>(a.type);
                out->attach_surface = a.spawnOnSurface ? 1 : 0;
                out->attach_use_normal = a.useNormalForVelocity ? 1 : 0;
                break;
            }
        out->is_physics_emitter = e.isPhysicsEmitter ? 1 : 0;
        out->bounciness = e.bounciness;
        out->friction = e.friction;
        out->mesh_up_axis[0] = e.meshParticleUpAxis[0];
        out->mesh_up_axis[1] = e.meshParticleUpAxis[1];
        out->mesh_up_axis[2] = e.meshParticleUpAxis[2];
        out->mesh_roll_axis[0] = e.meshParticleRollAxis[0];
        out->mesh_roll_axis[1] = e.meshParticleRollAxis[1];
        out->mesh_roll_axis[2] = e.meshParticleRollAxis[2];
        out->spawn_direction_tracks_target = e.spawnDirectionTracksTarget ? 1 : 0;
        out->can_particles_splat = e.canParticlesSplat ? 1 : 0;
        out->splat_width = e.splat ? e.splat->width : 0.0F;
        out->volume_type = -1;
        if (e.spawnVolume)
        {
            const auto &v = *e.spawnVolume;
            out->volume_type = v.type;
            out->spawn_within_volume = v.spawnWithinVolume ? 1 : 0;
            out->invert_volume_normals = v.invertNormals ? 1 : 0;
            out->normals_as_direction = v.normalsAsDirection ? 1 : 0;
            out->volume_radius = v.radius;
            out->cylinder_length = v.cylinderLength;
            std::memcpy(out->cylinder_axis, v.cylinderAxis.data(), sizeof(float) * 3);
            std::memcpy(out->box_min, v.boxMin.data(), sizeof(float) * 3);
            std::memcpy(out->box_max, v.boxMax.data(), sizeof(float) * 3);
        }
        return 1;
    }

    const char *dl_effect_emitter_text(const dl_effect *effect, uint32_t item, uint32_t which)
    {
        if (item >= effect->texts.size() || which >= 6)
            return "";
        return effect->texts[item][which].c_str();
    }

    int dl_effect_emitter_splat(const dl_effect *effect, uint32_t item, dl_splat *out)
    {
        if (item >= effect->effect.items.size() || !effect->effect.items[item].emitter ||
            !effect->effect.items[item].emitter->splat)
            return 0;
        const auto &s = *effect->effect.items[item].emitter->splat;
        *out = dl_splat{};
        out->width = s.width;
        out->height = s.height;
        out->samples_width = s.samplesWidth;
        out->samples_height = s.samplesHeight;
        out->orientation_range = s.orientationRange;
        out->life = s.life;
        out->flipbook_type = s.flipbookType;
        out->flipbook_frames_per_second = s.flipbookFramesPerSecond;
        out->flipbook_rows = s.flipbookRows;
        out->flipbook_columns = s.flipbookColumns;
        out->flipbook_random_start_frame = s.flipbookRandomStartFrame ? 1 : 0;
        out->hold_last_frame = s.holdLastFrame ? 1 : 0;
        std::memcpy(out->colour_multiplier, s.ageMapColourMultiplier.data(), sizeof(float) * 4);
        out->age_key_count = static_cast<uint32_t>(s.ageMap.size());
        return 1;
    }

    int dl_effect_emitter_splat_age_map(const dl_effect *effect, uint32_t item, dl_age_key *out)
    {
        if (item >= effect->effect.items.size() || !effect->effect.items[item].emitter ||
            !effect->effect.items[item].emitter->splat)
            return 0;
        const auto &keys = effect->effect.items[item].emitter->splat->ageMap;
        for (std::size_t i = 0; i < keys.size(); ++i)
        {
            out[i].life_elapsed = keys[i].lifeElapsed;
            out[i].scale_x = keys[i].scaleX;
            out[i].scale_y = keys[i].scaleY;
            std::memcpy(out[i].colour, keys[i].colour.data(), sizeof(float) * 4);
        }
        return 1;
    }

    int dl_effect_emitter_age_map(const dl_effect *effect, uint32_t item, dl_age_key *out)
    {
        if (item >= effect->effect.items.size() || !effect->effect.items[item].emitter)
            return 0;
        const auto &keys = effect->effect.items[item].emitter->ageMap;
        for (std::size_t i = 0; i < keys.size(); ++i)
        {
            out[i].life_elapsed = keys[i].lifeElapsed;
            out[i].scale_x = keys[i].scaleX;
            out[i].scale_y = keys[i].scaleY;
            std::memcpy(out[i].colour, keys[i].colour.data(), sizeof(float) * 4);
        }
        return 1;
    }

    int dl_effect_light_of(const dl_effect *effect, uint32_t item, dl_effect_light *out)
    {
        if (item >= effect->effect.items.size() || !effect->effect.items[item].light)
            return 0;
        const auto &l = *effect->effect.items[item].light;
        *out = dl_effect_light{};
        std::memcpy(out->colour, l.colour.data(), sizeof(float) * 4);
        out->radius = l.radius;
        out->intensity_variation = l.intensityVariation;
        out->intensity_period = l.intensityPeriod;
        out->intensity_period_delta = l.intensityPeriodDelta;
        out->affect_domain = l.affectDomain;
        out->use_variation_tint = l.useVariationTint ? 1 : 0;
        return 1;
    }

    uint32_t dl_effect_volume_mesh(const dl_effect *effect, uint32_t item, const float **points,
                                   const uint16_t **indices, uint32_t *index_count)
    {
        *points = nullptr;
        *indices = nullptr;
        *index_count = 0;
        if (item >= effect->effect.items.size() || !effect->effect.items[item].emitter ||
            !effect->effect.items[item].emitter->spawnVolume)
            return 0;
        const auto &v = *effect->effect.items[item].emitter->spawnVolume;
        static_assert(sizeof(core::effect::Vector) == sizeof(float) * 3);
        *points = v.points.empty() ? nullptr : v.points.front().data();
        *indices = v.indices.empty() ? nullptr : v.indices.data();
        *index_count = static_cast<uint32_t>(v.indices.size());
        return static_cast<uint32_t>(v.points.size());
    }

    dl_events *dl_events_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_events * {
            Parsed parsed;
            if (!parsed.Parse(data, len, "events"))
                return nullptr;
            auto events = core::clip::EventsOf(*parsed.file);
            if (!events)
            {
                Fail("not a clip's events");
                return nullptr;
            }
            auto out = std::make_unique<dl_events>();
            out->events = std::move(*events);
            for (const auto &e : out->events)
                out->texts.push_back(Utf8(e.text));
            return out.release();
        });
    }

    void dl_events_free(dl_events *events)
    {
        delete events;
    }

    uint32_t dl_events_count(const dl_events *events)
    {
        return static_cast<uint32_t>(events->events.size());
    }

    int dl_events_event(const dl_events *events, uint32_t at, double *time, uint32_t *id, uint32_t *target)
    {
        if (at >= events->events.size())
            return 0;
        const auto &e = events->events[at];
        *time = e.time;
        *id = e.id;
        *target = e.target;
        return 1;
    }

    const char *dl_events_text(const dl_events *events, uint32_t at)
    {
        return at < events->texts.size() ? events->texts[at].c_str() : "";
    }

    // -- Collision

    static paragon::physics::Geometry QueryGeometryOf(const dl_geometry &g)
    {
        return {static_cast<core::collision::Kind>(g.kind),
                {g.a[0], g.a[1], g.a[2]},
                {g.b[0], g.b[1], g.b[2]},
                {g.rotation[0], g.rotation[1], g.rotation[2], g.rotation[3]},
                g.radius};
    }

    int dl_geometry_ray(const dl_geometry *geometry, const float from[3], const float direction[3], float reach,
                         float *distance)
    {
        return Guard([&] {
            const auto hit = paragon::physics::Ray(QueryGeometryOf(*geometry), {from[0], from[1], from[2]},
                                                    {direction[0], direction[1], direction[2]}, reach);
            if (!hit)
                return 0;
            *distance = *hit;
            return 1;
        });
    }

    int dl_geometry_overlaps_sphere(const dl_geometry *geometry, const float centre[3], float radius)
    {
        return Guard([&] {
            return paragon::physics::OverlapsSphere(QueryGeometryOf(*geometry), {centre[0], centre[1], centre[2]},
                                                       radius) ? 1 : 0;
        });
    }

    int dl_geometry_overlaps(const dl_geometry *a, const dl_geometry *b)
    {
        return Guard([&] { return paragon::physics::Overlaps(QueryGeometryOf(*a), QueryGeometryOf(*b)) ? 1 : 0; });
    }

    dl_collision *dl_collision_new(void)
    {
        return new dl_collision{};
    }

    void dl_collision_free(dl_collision *c)
    {
        delete c;
    }

    int64_t dl_collision_add_level(dl_collision *c, const uint8_t *data, size_t len)
    {
        return Guard([&]() -> int64_t {
            auto bytes = Copied(data, len);
            auto physics = core::collision::StaticPhysicsOf(bytes);
            if (!physics)
            {
                Fail("not a static physics collection");
                return -1;
            }
            if (!physics->xml && !physics->binary)
            {
                Fail("the static physics stream is neither XML nor NXU's binary form: core read its records alone");
                return -1;
            }
            int64_t shapes = 0;
            for (const auto &actor : physics->actors)
                for (const auto &shape : actor.shapes)
                {
                    const auto pose = core::collision::Compose(actor.globalPose, shape.localPose);
                    const core::collision::TriangleMesh *mesh =
                        shape.mesh >= 0 && static_cast<size_t>(shape.mesh) < physics->meshes.size()
                            ? &physics->meshes[static_cast<size_t>(shape.mesh)]
                            : nullptr;
                    const auto local =
                        shape.kind == core::collision::Kind::Mesh ? MeshTriangles(mesh) : std::vector<Tri>{};
                    if (local.empty() && !PrimitiveKind(shape.kind))
                        continue;
                    c->triangles += local.size();
                    // The actor record's fourth word, the surface's sound row (0x0081C4F0 reads the record's +0xC).
                    const std::int32_t sound =
                        actor.record >= 0 && static_cast<size_t>(actor.record) < physics->actorRecords.size()
                            ? physics->actorRecords[static_cast<size_t>(actor.record)].sound
                            : 0;
                    if (!local.empty())
                        c->level.Add(shape.groupsMask[0], actor.room, sound, local, pose);
                    else
                        c->solids.push_back({shape.groupsMask[0], shape.kind, shape.dimensions, shape.radius,
                                             shape.height, pose, actor.room, sound});
                    ++shapes;
                }
            c->level.Build();
            c->solidIndex = SolidIndex(c->solids);
            c->controllerScene.reset();
            return shapes;
        });
    }

    dl_shapes *dl_shapes_parse(const uint8_t *phy, size_t len)
    {
        return Guard([&]() -> dl_shapes * {
            Parsed parsed;
            if (!parsed.Parse(phy, len, "model physics"))
                return nullptr;
            auto out = std::make_unique<dl_shapes>();
            out->shapes = core::collision::ShapesOf(*parsed.file);
            for (const auto &s : out->shapes)
                out->nodes.push_back(Utf8(s.node));
            return out.release();
        });
    }

    void dl_shapes_free(dl_shapes *shapes)
    {
        delete shapes;
    }

    uint32_t dl_shapes_count(const dl_shapes *shapes)
    {
        return static_cast<uint32_t>(shapes->shapes.size());
    }

    int dl_shapes_at(const dl_shapes *shapes, uint32_t at, dl_shape *out)
    {
        if (at >= shapes->shapes.size())
            return 0;
        const auto &s = shapes->shapes[at];
        *out = dl_shape{};
        out->kind = static_cast<int32_t>(s.kind);
        // The shape's pose in its model as the engine hands it to PhysX, a capsule stood up (core LocalPoseOf).
        const auto local = core::collision::LocalPoseOf(s);
        const auto rotation = QuaternionOf(local.rotation);
        std::memcpy(out->position, local.translation.data(), sizeof(float) * 3);
        std::memcpy(out->rotation, rotation.data(), sizeof(float) * 4);
        std::memcpy(out->dimensions, s.dimensions.data(), sizeof(float) * 3);
        out->radius = s.radius;
        out->height = s.height;
        out->allow_emitter_spawn = s.allowEmitterSpawn ? 1 : 0;
        out->volume = s.volume;
        out->mask = s.mask;
        return 1;
    }

    const char *dl_shapes_node(const dl_shapes *shapes, uint32_t at)
    {
        return at < shapes->nodes.size() ? shapes->nodes[at].c_str() : "";
    }

    int64_t dl_collision_add_prop(dl_collision *c, const uint8_t *phy, size_t len, const uint8_t *mmh, size_t mmh_len,
                                  const float at[3], const float turn[4])
    {
        return Guard([&]() -> int64_t {
            Parsed parsed;
            if (!parsed.Parse(phy, len, "placeable collision"))
                return -1;
            // Each shape in its .mmh node's frame, a capsule stood up, as the engine poses the actor (core ShapesOf
            // with the model and LocalPoseOf; DAOLib dev/COLLISION.md section 2). Without the model, the file's own
            // poses.
            Parsed model;
            std::optional<core::model::Hierarchy> hierarchy;
            if (mmh != nullptr && mmh_len > 0 && model.Parse(mmh, mmh_len, "model hierarchy"))
                hierarchy = core::model::HierarchyOf(*model.file);
            const auto shapes = hierarchy ? core::collision::ShapesOf(*parsed.file, *hierarchy)
                                          : core::collision::ShapesOf(*parsed.file);
            const auto placed = PoseOf({turn[0], turn[1], turn[2], turn[3]}, {at[0], at[1], at[2]});
            dl_collision::Prop prop;
            prop.placed = placed;
            if (hierarchy)
                prop.soundMaterial = hierarchy->SoundMaterial();
            const auto phyHash = std::hash<std::string_view>{}(
                std::string_view(reinterpret_cast<const char *>(phy), len));
            for (std::size_t index = 0; index < shapes.size(); ++index)
            {
                const auto &shape = shapes[index];
                const auto pose = core::collision::Compose(placed, core::collision::LocalPoseOf(shape));
                if (shape.kind == core::collision::Kind::Mesh)
                {
                    // A triangle-mesh shape (DAOLib #275: points and triangles in the shape's own frame, posed by
                    // LocalPoseOf as a box is), cooked once per model and shared. It stands at its rest pose: a mesh under a
                    // moving node (a door's leaf) is not followed (inferred: the scene moves primitives only).
                    auto &cooked = c->meshCache[{phyHash, index}];
                    if (!cooked)
                    {
                        const auto local = MeshTriangles(&shape.mesh);
                        if (local.empty())
                            continue;
                        cooked = std::make_shared<const paragon::physics::Mesh>(local);
                        c->triangles += local.size();
                    }
                    prop.meshes.AddShared(shape.mask, cooked, pose);
                    continue;
                }
                if (!PrimitiveKind(shape.kind))
                    continue;
                if (hierarchy && shape.objectType == 1 && !shape.node.empty())
                {
                    // Its pose under its node: LocalPoseOf without the node's rest frame.
                    auto bare = shape;
                    bare.frame = core::collision::Pose{};
                    auto node = Utf8(shape.node);
                    std::ranges::transform(node, node.begin(),
                                           [](unsigned char ch) { return static_cast<char>(std::tolower(ch)); });
                    if (std::ranges::find(prop.nodes, node) == prop.nodes.end())
                        prop.nodes.push_back(node);
                    prop.followers.push_back({prop.solids.size(), node, core::collision::LocalPoseOf(bare)});
                }
                prop.solids.push_back({shape.mask, shape.kind, shape.dimensions, shape.radius, shape.height, pose});
            }
            prop.meshes.Build();
            prop.solidIndex = SolidIndex(prop.solids);
            if (prop.meshes.entries.empty() && prop.solids.empty())
                return -1;
            c->props.push_back(std::move(prop));
            c->controllerScene.reset();
            return static_cast<int64_t>(c->props.size() - 1);
        });
    }

    // SpeedTreeInstance::CreatePhysicsActor 0x005313E0: per collision object a sphere, capsule or box with every
    // dimension times the instance's scale and a pose of the object's position times the scale and its angles
    // (Quaternion::FromYawPitchRoll 0x0052E6D0, the three degrees converted by 0.01745328, about x, y, z in turn: the
    // matrix is Rx Ry Rz, checked against brc000d.opf's capsule for a tree with all three angles, to 1e-7, and its
    // translation too); a capsule's inner pose is the
    // prototype's (0x0052D380: R_x(-pi/2), (0, 0, radius + height / 2)). The actor is the instance's place turned by
    // its heading about z (FromYawPitchRoll(0, 0, yaw)). Every shape's groups mask is 0x01001020 (0x0053167B).
    int64_t dl_collision_add_trees(dl_collision *c, const dl_tree_instance *trees, size_t count)
    {
        return Guard([&]() -> int64_t {
            constexpr float kDegrees = 0.01745328F;
            constexpr std::uint32_t kMask = 0x01001020;
            const auto axis = [](int a, float angle) {
                std::array<float, 4> q{};
                q[static_cast<size_t>(a)] = std::sin(angle * 0.5F);
                q[3] = std::cos(angle * 0.5F);
                return q;
            };
            const auto multiply = [](const std::array<float, 4> &p, const std::array<float, 4> &q) {
                return std::array<float, 4>{p[3] * q[0] + p[0] * q[3] + p[1] * q[2] - p[2] * q[1],
                                            p[3] * q[1] - p[0] * q[2] + p[1] * q[3] + p[2] * q[0],
                                            p[3] * q[2] + p[0] * q[1] - p[1] * q[0] + p[2] * q[3],
                                            p[3] * q[3] - p[0] * q[0] - p[1] * q[1] - p[2] * q[2]};
            };
            int64_t added = 0;
            for (size_t i = 0; i < count; ++i)
            {
                const auto &tree = trees[i];
                const auto actor = PoseOf(axis(2, tree.yaw), {tree.at[0], tree.at[1], tree.at[2]});
                for (size_t k = 0; k < tree.count; ++k)
                {
                    const auto &o = tree.objects[k];
                    Solid solid;
                    solid.bits0 = kMask;
                    const float s = tree.scale;
                    switch (o.kind)
                    {
                    case 0:
                        solid.kind = core::collision::Kind::Sphere;
                        solid.radius = s * o.dimensions[0];
                        break;
                    case 1:
                        solid.kind = core::collision::Kind::Capsule;
                        solid.radius = s * o.dimensions[0];
                        solid.height = s * o.dimensions[1];
                        break;
                    case 2:
                        solid.kind = core::collision::Kind::Box;
                        solid.dimensions = {s * o.dimensions[0], s * o.dimensions[1], s * o.dimensions[2]};
                        break;
                    default:
                        continue;
                    }
                    const auto turn = multiply(multiply(axis(0, o.angles[0] * kDegrees), axis(1, o.angles[1] * kDegrees)),
                                               axis(2, o.angles[2] * kDegrees));
                    auto local = PoseOf(turn, {s * o.position[0], s * o.position[1], s * o.position[2]});
                    if (o.kind == 1)
                        local = core::collision::Compose(
                            local, PoseOf(axis(0, -1.57079637F), {0.0F, 0.0F, solid.radius + solid.height * 0.5F}));
                    solid.pose = core::collision::Compose(actor, local);
                    c->solids.push_back(solid);
                    ++added;
                }
            }
            if (added > 0)
            {
                c->solidIndex = SolidIndex(c->solids);
                c->controllerScene.reset();
            }
            return added;
        });
    }

    void dl_collision_prop_enable(dl_collision *c, uint32_t prop, int enabled)
    {
        if (prop < c->props.size() && c->props[prop].enabled != (enabled != 0))
        {
            c->props[prop].enabled = enabled != 0;
            c->controllerScene.reset();
        }
    }

    void dl_collision_prop_set_mask(dl_collision *c, uint32_t prop, uint32_t mask)
    {
        if (prop < c->props.size() && c->props[prop].mask != mask)
        {
            c->props[prop].mask = mask;
            c->controllerScene.reset();
        }
    }

    uint32_t dl_collision_prop_node_count(const dl_collision *c, uint32_t prop)
    {
        return prop < c->props.size() ? static_cast<uint32_t>(c->props[prop].nodes.size()) : 0;
    }

    const char *dl_collision_prop_node(const dl_collision *c, uint32_t prop, uint32_t at)
    {
        if (prop >= c->props.size() || at >= c->props[prop].nodes.size())
            return "";
        return c->props[prop].nodes[at].c_str();
    }

    void dl_collision_prop_set_node_pose(dl_collision *c, uint32_t prop, const char *node, const float turn[4],
                                         const float at[3])
    {
        if (prop >= c->props.size() || node == nullptr)
            return;
        auto &p = c->props[prop];
        const auto frame = core::collision::Compose(
            p.placed, PoseOf({turn[0], turn[1], turn[2], turn[3]}, {at[0], at[1], at[2]}));
        bool moved = false;
        for (const auto &follower : p.followers)
        {
            if (follower.node != node)
                continue;
            auto &solid = p.solids[follower.solid];
            solid.pose = core::collision::Compose(frame, follower.inner);
            // Its kinematic actor moved where it is, the scene kept (PhysicsActor::SetGlobalPose 0x0081E860), not
            // rebuilt: a looping idle (a pressure plate's) moves its node every frame.
            if (c->controllerScene && follower.actor)
                c->controllerScene->SetPose(*follower.actor, solid.kind, solid.dimensions, solid.radius, solid.height,
                                            solid.pose);
            moved = true;
        }
        if (moved)
            p.solidIndex = SolidIndex(p.solids);
    }

    uint32_t dl_collision_prop_trigger_overlaps(const dl_collision *c, uint32_t prop, const float feet[3],
                                                float radius, float height, float centre_above, float margin,
                                                uint32_t mask_bit, uint32_t *out, uint32_t capacity)
    {
        // The trigger twin of each box of the .phy: its half-extents plus the margin, at the box's pose, kept when its
        // own groups mask has the bit (the collision branch of CPhysicsTriggerReport::OnTrigger 0x007E96B0). Whether the
        // prop is enabled does not matter: a door's blocking is a groups mask on the solid shapes, not on the triggers.
        std::uint32_t found = 0;
        if (prop >= c->props.size())
            return 0;
        const auto capsule =
            core::collision::CreatureCapsule({feet[0], feet[1], feet[2]}, radius, height, centre_above);
        const auto &solids = c->props[prop].solids;
        for (std::size_t at = 0; at < solids.size(); ++at)
        {
            const auto &s = solids[at];
            if (s.kind != core::collision::Kind::Box || (s.bits0 & mask_bit) == 0)
                continue;
            const core::Point grown{s.dimensions[0] + margin, s.dimensions[1] + margin, s.dimensions[2] + margin};
            if (!paragon::physics::Overlaps(capsule, s.kind, grown, s.radius, s.height, s.pose))
                continue;
            if (found < capacity && out != nullptr)
                out[found] = static_cast<std::uint32_t>(at);
            ++found;
        }
        return found;
    }

    uint32_t dl_collision_prop_own_mask(const dl_collision *c, uint32_t prop)
    {
        // The OR of the shapes' own masks: what the engine keeps at a placeable's +0x6D8 (PhysicsObject slot 20,
        // 0x00839080 -> 0x0081E6C0; DAOLib dev/COLLISION.md section 2).
        std::uint32_t mask = 0;
        if (prop < c->props.size())
        {
            for (const auto &tree : c->props[prop].meshes.entries)
                mask |= tree.bits0;
            for (const auto &solid : c->props[prop].solids)
                mask |= solid.bits0;
        }
        return mask;
    }

    uint64_t dl_collision_triangle_count(const dl_collision *c)
    {
        return c->triangles;
    }

    int dl_collision_level_meets(const dl_collision *c, uint32_t mask)
    {
        for (const auto &tree : c->level.entries)
            if (core::collision::Meets(tree.bits0, mask))
                return 1;
        for (const auto &solid : c->solids)
            if (core::collision::Meets(solid.bits0, mask))
                return 1;
        return 0;
    }

    int dl_collision_cast(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                          dl_collision_hit *hit)
    {
        const core::Point a{from[0], from[1], from[2]};
        const core::Point d{to[0] - from[0], to[1] - from[1], to[2] - from[2]};
        const float length = std::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
        if (length <= 0)
            return 0;
        // The direction is a unit, so the hit's distance is in metres.
        const core::Point unit{d[0] / length, d[1] / length, d[2] / length};
        return NearestHit(*c, a, unit, mask, 1e-4F, length, *hit) ? 1 : 0;
    }

    int dl_collision_overlap_capsule(const dl_collision *c, const float feet[3], float radius, float height,
                                     float centre_above, uint32_t mask)
    {
        // OverlapCapsule (0x0082EC20) as the snap asks it (0x006B1600): the creature's vertical capsule against every
        // shape the mask meets, a sphere, box or capsule as a solid, a mesh by its triangles where one also meets the
        // capsule's box (DAOLib #233, #345).
        const auto capsule =
            core::collision::CreatureCapsule({feet[0], feet[1], feet[2]}, radius, height, centre_above);
        return CapsuleMeets(*c, capsule, mask, BoxOf(capsule)) ? 1 : 0;
    }

    int dl_collision_overlap_sphere(const dl_collision *c, const float centre[3], float radius, uint32_t mask)
    {
        // OverlapSphere (0x0082E980, the scene's slot +0x1C4): PhysX's answer alone, with no second mesh test.
        const auto sphere = core::collision::SphereAt({centre[0], centre[1], centre[2]}, radius);
        return CapsuleMeets(*c, sphere, mask) ? 1 : 0;
    }

    int dl_collision_sweep_capsule(const dl_collision *c, const float from[3], const float to[3], float radius,
                                   float height, uint32_t mask, float centre[3])
    {
        // SweepCapsule (0x0082F600, DAOLib dev/COLLISION.md section 6) through CPU PhysX (#306): a capsule from `from`
        // to `from` + (0, 0, height) moved along `to` - `from`, one hit for each shape the mask meets at its first
        // touch, then the explore camera's wrapper (0x006490B0): the hit nearest the start, its point plus its normal
        // times the radius. The original 2.8 initial-overlap report remains unread; the API's hold-start policy is
        // explicit below.
        const core::Point a{from[0], from[1], from[2]};
        const core::Capsule capsule{a, core::Point{a[0], a[1], a[2] + height}, radius};
        // The camera ABI holds its centre at the start for an initial overlap.
        // PhysX sweep positions are undefined there; test with the SDK overlap
        // query before adding radius * normal, including when motion is zero.
        if (CapsuleMeets(*c, capsule, mask))
        {
            std::copy(a.begin(), a.end(), centre);
            return 1;
        }
        const core::Point motion{to[0] - from[0], to[1] - from[1], to[2] - from[2]};
        std::vector<core::collision::ShapeHit> hits;
        auto sweep = [&](const MaskedMeshes &trees, const std::vector<Solid> &solids,
                         const paragon::physics::Bounds &index, std::uint32_t over) {
            auto bits = [over](std::uint32_t own) { return over != 0 ? over : own; };
            for (const auto &tree : trees.entries)
                if (core::collision::Meets(bits(tree.bits0), mask))
                    if (auto h = tree.mesh->Sweep(capsule, motion, tree.pose))
                        hits.push_back(core::collision::ShapeHit{*h, bits(tree.bits0)});
            for (const auto at : index.Sweep(capsule, motion))
            {
                const auto &s = solids[at];
                if (core::collision::Meets(bits(s.bits0), mask))
                    if (auto h =
                            paragon::physics::Sweep(capsule, motion, s.kind, s.dimensions, s.radius, s.height, s.pose))
                        hits.push_back(core::collision::ShapeHit{*h, bits(s.bits0)});
            }
        };
        sweep(c->level, c->solids, *c->solidIndex, 0);
        for (const auto &prop : c->props)
            if (prop.enabled)
                sweep(prop.meshes, prop.solids, *prop.solidIndex, prop.mask);
        const auto point = core::collision::PickedCentre(hits, a, radius, core::collision::Pick::Nearest);
        if (!point)
            return 0;
        std::memcpy(centre, point->data(), sizeof(float) * 3);
        return 1;
    }

    int dl_collision_sweep_first(const dl_collision *c, const float p0[3], float height, float radius,
                                 const float motion[3], uint32_t mask, const float *others, uint32_t count,
                                 dl_sweep_hit *out)
    {
        return Guard([&]() -> int {
            // A character controller's sweep (the nearest of what it meets, as PhysX's `CollideGeoms` keeps it;
            // crates/paragon/src/ground/controller.rs, #72): the earliest touch of the capsule over the scene's shapes
            // the mask meets and the other controllers' capsules. PhysX 5.9.1 supplies the geometry sweeps (#306), with
            // meshes cooked from DAOLib's decoded triangles and analytic primitive shapes, not their raycast
            // tessellations.
            //
            // A touch at the start (distance 0) is no touch, whatever was touched: ported from PhysX 5's `CollideGeoms`
            // (physx/source/physxcharacterkinematic/src/CctCharacterController.cpp, NVIDIA-Omniverse/PhysX at
            // b97365c6ddb32fda8469bc788ec18024862b0368, BSD 3-Clause; THIRD-PARTY-NOTICES.md), which keeps a contact
            // only when its distance is under the best so far and, with no overlap recovery (`SweepTest::doSweepTest`
            // passes discardInitialOverlap = !mOverlapRecovery; the game's controller has none, controller.rs VANILLA
            // 7), drops every contact at distance 0. So a creature standing in another, or in a shape, walks out of it
            // instead of being held still (#246: the siege's corpses, two to a place, never moved). Confirmed against
            // the game's nxcharacter.dll as an oracle for the other controllers, boxes, spheres and capsules; for a
            // mesh the oracle is not read [I].
            const core::Point a{p0[0], p0[1], p0[2]};
            const core::Capsule capsule{a, core::Point{a[0], a[1], a[2] + height}, radius};
            const core::Point move{motion[0], motion[1], motion[2]};
            std::optional<core::SweepHit> earliest;
            uint32_t bits0 = 0;
            int32_t other = -1;
            auto keep = [&](const std::optional<core::SweepHit> &h, uint32_t bits, int32_t which) {
                // CollideGeoms: a contact at distance 0 is dropped (above).
                if (h && h->t > 0 && (!earliest || h->t < earliest->t))
                {
                    earliest = h;
                    bits0 = bits;
                    other = which;
                }
            };
            auto sweep = [&](const MaskedMeshes &trees, const std::vector<Solid> &solids,
                             const paragon::physics::Bounds &index, std::uint32_t over) {
                auto bits = [over](std::uint32_t own) { return over != 0 ? over : own; };
                for (const auto &tree : trees.entries)
                    if (tree.mesh && core::collision::Meets(bits(tree.bits0), mask))
                        keep(tree.mesh->Sweep(capsule, move, tree.pose), bits(tree.bits0), -1);
                for (const auto at : index.Sweep(capsule, move))
                {
                    const auto &s = solids[at];
                    if (core::collision::Meets(bits(s.bits0), mask))
                        keep(paragon::physics::Sweep(capsule, move, s.kind, s.dimensions, s.radius, s.height, s.pose),
                             bits(s.bits0), -1);
                }
            };
            if (c)
            {
                sweep(c->level, c->solids, *c->solidIndex, 0);
                for (const auto &prop : c->props)
                    if (prop.enabled)
                        sweep(prop.meshes, prop.solids, *prop.solidIndex, prop.mask);
            }
            for (uint32_t i = 0; others && i < count; ++i)
            {
                const float *o = others + static_cast<size_t>(i) * 5;
                const core::Capsule them{core::Point{o[0], o[1], o[2]}, core::Point{o[0], o[1], o[2] + o[3]}, o[4]};
                keep(paragon::physics::Sweep(capsule, move, them), 0, static_cast<int32_t>(i));
            }
            if (!earliest)
                return 0;
            out->t = earliest->t;
            std::memcpy(out->point, earliest->point.data(), sizeof(float) * 3);
            std::memcpy(out->normal, earliest->normal.data(), sizeof(float) * 3);
            out->bits0 = bits0;
            out->other = other;
            out->starts_inside = earliest->startsInside ? 1 : 0;
            return 1;
        });
    }

    int dl_collision_sweep_static(const dl_collision *c, const float centre[3], float radius, const float motion[3],
                                  dl_sweep_hit *out)
    {
        return Guard([&]() -> int {
            // Group 5 alone (COLLISION.md section 7): the level's meshes and solids at every bits0, no placeable.
            const core::Point a{centre[0], centre[1], centre[2]};
            const core::Capsule sphere{a, a, radius};
            const core::Point move{motion[0], motion[1], motion[2]};
            const bool moves = move[0] != 0 || move[1] != 0 || move[2] != 0;
            if (!c)
                return 0;
            if (moves)
            {
                std::optional<core::SweepHit> earliest;
                auto keep = [&](const std::optional<core::SweepHit> &h) {
                    // A contact at distance 0 is dropped, as sweep_first drops it (CollideGeoms, #246).
                    if (h && h->t > 0 && (!earliest || h->t < earliest->t))
                        earliest = h;
                };
                for (const auto &tree : c->level.entries)
                    if (tree.mesh)
                        keep(tree.mesh->Sweep(sphere, move, tree.pose));
                for (const auto at : c->solidIndex->Sweep(sphere, move))
                {
                    const auto &s = c->solids[at];
                    keep(paragon::physics::Sweep(sphere, move, s.kind, s.dimensions, s.radius, s.height, s.pose));
                }
                if (earliest)
                {
                    out->t = earliest->t;
                    std::memcpy(out->point, earliest->point.data(), sizeof(float) * 3);
                    std::memcpy(out->normal, earliest->normal.data(), sizeof(float) * 3);
                    out->bits0 = 0xFFFFFFFFu;
                    out->other = -1;
                    out->starts_inside = 0;
                    return 1;
                }
            }
            bool inside = false;
            for (const auto &tree : c->level.entries)
                inside = inside || (tree.mesh && tree.mesh->Overlaps(sphere, tree.pose));
            for (const auto at : c->solidIndex->Overlap(sphere))
            {
                const auto &s = c->solids[at];
                inside = inside || paragon::physics::Overlaps(sphere, s.kind, s.dimensions, s.radius, s.height, s.pose);
            }
            if (!inside)
                return 0;
            out->t = 0;
            std::memcpy(out->point, centre, sizeof(float) * 3);
            out->normal[0] = 0;
            out->normal[1] = 0;
            out->normal[2] = 1;
            out->bits0 = 0xFFFFFFFFu;
            out->other = -1;
            out->starts_inside = 1;
            return 2;
        });
    }

    int dl_collision_controller_move(dl_collision *c, const dl_controller_move *move, const float *others,
                                      uint32_t count, float centre[3], uint32_t *flags)
    {
        return Guard([&] {
            const auto &m = *move;
            for (const float value : {m.centre[0], m.centre[1], m.centre[2], m.radius, m.height, m.motion[0],
                                       m.motion[1], m.motion[2], m.step, m.skin, m.slope, m.min_distance, m.dt})
                if (!std::isfinite(value))
                    throw std::runtime_error("non-finite PhysX controller move");
            if (m.radius <= 0 || m.height <= 0 || m.skin <= 0 || m.step < 0 || m.slope < 0 || m.slope > 1 ||
                m.min_distance <= 0 || m.dt < 0)
                throw std::runtime_error("invalid PhysX controller move dimensions");
            std::vector<core::Capsule> capsules;
            capsules.reserve(count);
            for (uint32_t i = 0; i < count; ++i)
            {
                const auto *o = others + static_cast<size_t>(i) * 5;
                for (size_t j = 0; j < 5; ++j)
                    if (!std::isfinite(o[j]))
                        throw std::runtime_error("non-finite PhysX other controller");
                if (o[3] <= 0 || o[4] <= 0)
                    throw std::runtime_error("invalid PhysX other controller dimensions");
                capsules.push_back({{o[0], o[1], o[2]}, {o[0], o[1], o[2] + o[3]}, o[4]});
            }
            if (!c->controllerScene)
            {
                auto scene = std::make_unique<paragon::physics::ControllerScene>();
                auto add = [&](const MaskedMeshes &meshes, const std::vector<Solid> &solids, uint32_t mask) {
                    for (const auto &mesh : meshes.entries)
                        scene->Add(*mesh.mesh, mask != 0 ? mask : mesh.bits0, mesh.pose);
                    for (const auto &s : solids)
                        scene->Add(s.kind, s.dimensions, s.radius, s.height, s.pose, mask != 0 ? mask : s.bits0);
                };
                // Which shapes the creature's controller sweeps: NxController::move's second argument is activeGroups, a
                // mask of PhysX shape-group indices (CCCreature::UpdateController 0x006B6880 passes 0x2011134: groups 2,
                // 4, 5, 8, 12, 16, 24, 25), beside the groups mask this scene's filter tests. The level's shapes are
                // group 5 (set at load, 0x0082A830 and UserDataEncoder), the other controllers 4. A placeable's shapes
                // are group 8 whatever its .phy says (MMHCollisionGroup is 0 in every file): PhysicsObject::CreateActor
                // (0x00839DA0) hands PhysicsActor::Create (0x00820470) group 3 for a creature's object (0x00839EA2,
                // after GetCreatureById 0x005D58C0) and 8 for a placeable's (0x00839EB9, after GetPlaceableById
                // 0x005D5B40), and Create gives each shape that group. So both lists below are swept, as the exe's
                // controller sweeps them; a creature's own body shapes (group 3) and a model that is neither's
                // (its file's group, 0) are not, and neither is in this scene.
                add(c->level, c->solids, 0);
                for (auto &prop : c->props)
                {
                    for (auto &follower : prop.followers)
                        follower.actor.reset();
                    if (!prop.enabled)
                        continue;
                    const auto bits = [&](uint32_t own) { return prop.mask != 0 ? prop.mask : own; };
                    for (const auto &mesh : prop.meshes.entries)
                        scene->Add(*mesh.mesh, bits(mesh.bits0), mesh.pose);
                    for (std::size_t i = 0; i < prop.solids.size(); ++i)
                    {
                        const auto &s = prop.solids[i];
                        const auto follower = std::ranges::find(prop.followers, i, &dl_collision::Prop::Follower::solid);
                        const bool kinematic = follower != prop.followers.end();
                        const auto actor =
                            scene->Add(s.kind, s.dimensions, s.radius, s.height, s.pose, bits(s.bits0), kinematic);
                        if (kinematic)
                            follower->actor = actor;
                    }
                }
                c->controllerScene = std::move(scene);
            }
            core::Point at;
            *flags = c->controllerScene->Move({m.centre[0], m.centre[1], m.centre[2]}, m.radius, m.height,
                                               {m.motion[0], m.motion[1], m.motion[2]}, m.step, m.skin, m.slope,
                                               m.min_distance, m.dt, m.mask, capsules, at);
            std::copy(at.begin(), at.end(), centre);
            return 1;
        });
    }

    uint32_t dl_collision_room_hits(const dl_collision *c, const float at[3], int32_t *rooms, uint32_t capacity)
    {
        // IAreaLayout::RoomAt 0x005D1E00: a ray from (x, y, z + 2) down (0, 0, -1), unbounded, under the static geometry's
        // 0x20. Each hit in report order whose room id (hit +0x34) is not -1 and whose groups bits0 (hit +0x20) lack bit 2
        // (the value 4, Placeables: `shr edx, 2; test dl, 1` at 0x005D1F13) is a candidate; the engine takes the first that
        // the layout's GetRoomById finds, which the caller knows. The SDK's report order is not read (COLLISION.md): nearest
        // first is inferred.
        const core::Point from{at[0], at[1], at[2] + 2.0F};
        const core::Point down{0, 0, -1};
        float least = 1e-4F;
        dl_collision_hit hit{};
        uint32_t n = 0;
        for (int i = 0; i < 64 && n < capacity && NearestHit(*c, from, down, core::collision::kRoomMask, least, 1e5F, hit);
             ++i)
        {
            if (hit.room != -1 && (hit.bits0 & 4U) == 0)
                rooms[n++] = hit.room;
            least = hit.distance + 1e-3F;
        }
        return n;
    }

    int32_t dl_collision_room_at(const dl_collision *c, const float at[3])
    {
        int32_t room = -1;
        return dl_collision_room_hits(c, at, &room, 1) != 0 ? room : -1;
    }

    static uint32_t CastAll(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                            dl_collision_hit *hits, uint32_t capacity, bool frontOnly)
    {
        const core::Point a{from[0], from[1], from[2]};
        const core::Point d{to[0] - from[0], to[1] - from[1], to[2] - from[2]};
        const float length = std::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
        if (length <= 0)
            return 0;
        const core::Point unit{d[0] / length, d[1] / length, d[2] / length};
        // A mesh shape is single-sided to a ray, and a solid is hit from outside only: a triangle seen from its back is no
        // hit (PhysX 2.8's NxTriangleMeshShapeDesc::meshFlags, NX_MESH_DOUBLE_SIDED, off; inferred, #285: the explore
        // camera sits in the level's invisible blocking volumes, and the game's cursor ray, from there, meets none of
        // their faces).
        uint32_t n = 0;
        float least = 1e-4F;
        bool back = false;
        while (n < capacity && NearestHit(*c, a, unit, mask, least, length, hits[n], &back))
        {
            // The next search begins past this hit: 1e-3 beyond it, and at least the next float up, which far out is more
            // than 1e-3 (past 16384 the step is lost to rounding, the same hit was found again and a back face, not
            // counted, kept the loop turning: a 100 km ray hung).
            least = std::max(hits[n].distance + 1e-3F, std::nextafter(hits[n].distance, std::numeric_limits<float>::infinity()));
            if (frontOnly && back)
                continue;
            ++n;
        }
        return n;
    }

    uint32_t dl_collision_cast_all(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                                   dl_collision_hit *hits, uint32_t capacity)
    {
        return CastAll(c, from, to, mask, hits, capacity, false);
    }

    uint32_t dl_collision_cast_all_front(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                                         dl_collision_hit *hits, uint32_t capacity)
    {
        return CastAll(c, from, to, mask, hits, capacity, true);
    }

} // extern "C"

// -- Sound (#30): an area's music and sound objects, FMOD event projects and sample banks

struct dl_fev
{
    core::fev::Project project;
    std::vector<core::fev::EventPath> events;
};

struct dl_fsb
{
    core::fsb::Bank bank;
};

namespace
{

void FillSound(const core::area::Sound &s, dl_sound_object *out)
{
    out->at[0] = s.placed.at[0];
    out->at[1] = s.placed.at[1];
    out->at[2] = s.placed.at[2];
    for (std::size_t i = 0; i < 4; ++i)
        out->turn[i] = s.placed.turn[i];
    // The constructor's 1 (0x00699BA4) stays where the instance lacks Active (ReadFields 0x0069AD39).
    out->active = s.placed.active.value_or(1);
    out->volume = s.volume;
    out->pitch = s.pitch;
    out->fade_in = s.fadeIn;
    out->fade_out = s.fadeOut;
    // Each of the four is empty when the struct lacks it, and the engine reads 0 then (0x007C21C0).
    out->max_distance_mult = s.maxDistanceMult.value_or(0.0F);
    out->cone_inside = s.coneInside.value_or(0.0F);
    out->cone_outside = s.coneOutside.value_or(0.0F);
    out->cone_volume = s.coneVolume.value_or(0.0F);
    out->present = (s.maxDistanceMult ? 1 : 0) | (s.coneInside ? 2 : 0) | (s.coneOutside ? 4 : 0) | (s.coneVolume ? 8 : 0);
    out->priority = s.priority;
    out->occludable = s.occludable ? 1 : 0;
    out->object_id = s.objectId;
}

} // namespace

extern "C"
{

    const char *dl_area_music_preset(const dl_area *area)
    {
        return area->area.musicPreset.c_str();
    }

    const char *dl_area_reverb_preset(const dl_area *area)
    {
        return area->area.reverbPreset.c_str();
    }

    uint32_t dl_area_sound_count(const dl_area *area)
    {
        return static_cast<uint32_t>(area->area.sounds.size());
    }

    int dl_area_sound(const dl_area *area, uint32_t at, dl_sound_object *out)
    {
        if (at >= area->area.sounds.size())
            return 0;
        FillSound(area->area.sounds[at], out);
        return 1;
    }

    const char *dl_area_sound_event(const dl_area *area, uint32_t at)
    {
        return at < area->area.sounds.size() ? area->area.sounds[at].sound.c_str() : "";
    }

    const char *dl_area_sound_tag(const dl_area *area, uint32_t at)
    {
        return at < area->area.sounds.size() ? area->area.sounds[at].placed.tag.c_str() : "";
    }

    uint32_t dl_area_trigger_sound_count(const dl_area *area, uint32_t trigger)
    {
        return trigger < area->area.triggers.size() ? static_cast<uint32_t>(area->area.triggers[trigger].sounds.size())
                                                    : 0;
    }

    int dl_area_trigger_sound(const dl_area *area, uint32_t trigger, uint32_t at, dl_sound_object *out)
    {
        if (trigger >= area->area.triggers.size() || at >= area->area.triggers[trigger].sounds.size())
            return 0;
        FillSound(area->area.triggers[trigger].sounds[at], out);
        return 1;
    }

    const char *dl_area_trigger_sound_event(const dl_area *area, uint32_t trigger, uint32_t at)
    {
        return trigger < area->area.triggers.size() && at < area->area.triggers[trigger].sounds.size()
                   ? area->area.triggers[trigger].sounds[at].sound.c_str()
                   : "";
    }

    const char *dl_area_trigger_reverb(const dl_area *area, uint32_t trigger)
    {
        return trigger < area->area.triggers.size() ? area->area.triggers[trigger].reverbPreset.c_str() : "";
    }

    int dl_area_trigger_music(const dl_area *area, uint32_t trigger, dl_area_music_trigger *out)
    {
        if (trigger >= area->area.triggers.size())
            return 0;
        const auto &t = area->area.triggers[trigger];
        out->enter_state = t.enterState;
        out->enter_delay_ms = t.enterStateDelay;
        out->exit_state = t.exitState;
        out->exit_delay_ms = t.exitStateDelay;
        return 1;
    }

    // -- FMOD event projects

    dl_fev *dl_fev_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_fev * {
            const auto bytes = Copied(data, len);
            auto project = core::fev::ProjectOf(bytes);
            if (!project)
            {
                Fail("not an FEV1 project");
                return nullptr;
            }
            auto out = std::make_unique<dl_fev>();
            out->project = std::move(*project);
            out->events = out->project.Events();
            return out.release();
        });
    }

    void dl_fev_free(dl_fev *fev)
    {
        delete fev;
    }

    const char *dl_fev_name(const dl_fev *fev)
    {
        return fev->project.name.c_str();
    }

    uint32_t dl_fev_bank_count(const dl_fev *fev)
    {
        return static_cast<uint32_t>(fev->project.banks.size());
    }

    const char *dl_fev_bank_name(const dl_fev *fev, uint32_t at)
    {
        return at < fev->project.banks.size() ? fev->project.banks[at].name.c_str() : "";
    }

    uint32_t dl_fev_event_count(const dl_fev *fev)
    {
        return static_cast<uint32_t>(fev->events.size());
    }

    const char *dl_fev_event_path(const dl_fev *fev, uint32_t at)
    {
        return at < fev->events.size() ? fev->events[at].path.c_str() : "";
    }

    uint32_t dl_fev_group_property_count(const dl_fev *fev)
    {
        size_t count = 0;
        for (const core::fev::Group &group : fev->project.groups)
            count += group.properties.size();
        return static_cast<uint32_t>(count);
    }

    int dl_fev_group_property(const dl_fev *fev, uint32_t at, dl_fev_group_property_info *out)
    {
        size_t left = at;
        for (const core::fev::Group &group : fev->project.groups)
        {
            if (left >= group.properties.size())
            {
                left -= group.properties.size();
                continue;
            }
            const core::fev::Property &property = group.properties[left];
            out->group = group.name.c_str();
            out->name = property.name.c_str();
            out->type = property.type;
            out->integer = property.integer;
            out->real = property.real;
            out->text = property.text.c_str();
            return 1;
        }
        return 0;
    }

    uint32_t dl_fev_event_property_count(const dl_fev *fev, uint32_t at)
    {
        return at < fev->events.size() ? static_cast<uint32_t>(fev->events[at].event->properties.size()) : 0;
    }

    int dl_fev_event_property(const dl_fev *fev, uint32_t at, uint32_t property, dl_fev_group_property_info *out)
    {
        if (at >= fev->events.size() || property >= fev->events[at].event->properties.size())
            return 0;
        const core::fev::Property &p = fev->events[at].event->properties[property];
        out->group = fev->events[at].path.c_str();
        out->name = p.name.c_str();
        out->type = p.type;
        out->integer = p.integer;
        out->real = p.real;
        out->text = p.text.c_str();
        return 1;
    }

    const char *dl_fev_event_category(const dl_fev *fev, uint32_t at)
    {
        return at < fev->events.size() ? fev->events[at].event->category.c_str() : "";
    }

    int dl_fev_event(const dl_fev *fev, uint32_t at, dl_fev_event_info *out)
    {
        if (at >= fev->events.size())
            return 0;
        const auto &e = *fev->events[at].event;
        out->volume = e.volume;
        out->pitch = e.pitch;
        out->pitch_randomization = e.pitchRandomization;
        out->volume_randomization = e.volumeRandomization;
        out->max_playbacks = e.maxPlaybacks;
        out->mode = e.mode;
        out->min_distance = e.minDistance;
        out->max_distance = e.maxDistance;
        out->cone_inside = e.coneInside;
        out->cone_outside = e.coneOutside;
        out->cone_outside_volume = e.coneOutsideVolume;
        out->fade_in_ms = e.fadeInMs;
        out->fade_out_ms = e.fadeOutMs;
        out->pan_level = e.panLevel;
        out->simple = e.simple ? 1 : 0;
        out->layers = static_cast<uint32_t>(e.layers.size());
        out->parameters = static_cast<uint32_t>(e.parameters.size());
        return 1;
    }

    const char *dl_fev_parameter(const dl_fev *fev, uint32_t at, uint32_t parameter, float *min, float *max)
    {
        if (at >= fev->events.size() || parameter >= fev->events[at].event->parameters.size())
            return "";
        const auto &p = fev->events[at].event->parameters[parameter];
        *min = p.min;
        *max = p.max;
        return p.name.c_str();
    }

    int dl_fev_layer(const dl_fev *fev, uint32_t at, uint32_t layer, int32_t *parameter, uint32_t *instances)
    {
        if (at >= fev->events.size() || layer >= fev->events[at].event->layers.size())
            return 0;
        const auto &l = fev->events[at].event->layers[layer];
        *parameter = l.parameter;
        *instances = static_cast<uint32_t>(l.instances.size());
        return 1;
    }

    int dl_fev_instance(const dl_fev *fev, uint32_t at, uint32_t layer, uint32_t instance, dl_fev_instance_info *out)
    {
        if (at >= fev->events.size() || layer >= fev->events[at].event->layers.size() ||
            instance >= fev->events[at].event->layers[layer].instances.size())
            return 0;
        const auto &i = fev->events[at].event->layers[layer].instances[instance];
        out->sound_definition = i.soundDefinition;
        out->start = i.start;
        out->length = i.length;
        out->loop_mode = i.loopMode;
        out->loop_count = i.loopCount;
        out->unknown1 = i.unknown1;
        return 1;
    }

    uint32_t dl_fev_envelope_count(const dl_fev *fev, uint32_t at, uint32_t layer)
    {
        if (at >= fev->events.size() || layer >= fev->events[at].event->layers.size())
            return 0;
        return static_cast<uint32_t>(fev->events[at].event->layers[layer].envelopes.size());
    }

    const char *dl_fev_envelope(const dl_fev *fev, uint32_t at, uint32_t layer, uint32_t envelope, int32_t *parameter,
                                uint32_t *points, uint32_t *flags)
    {
        if (at >= fev->events.size() || layer >= fev->events[at].event->layers.size() ||
            envelope >= fev->events[at].event->layers[layer].envelopes.size())
            return "";
        const auto &e = fev->events[at].event->layers[layer].envelopes[envelope];
        *parameter = e.parameter;
        *points = static_cast<uint32_t>(e.points.size());
        *flags = e.flags;
        return e.dsp.c_str();
    }

    int dl_fev_envelope_point(const dl_fev *fev, uint32_t at, uint32_t layer, uint32_t envelope, uint32_t point,
                              float *x, float *y, uint32_t *curve)
    {
        if (at >= fev->events.size() || layer >= fev->events[at].event->layers.size() ||
            envelope >= fev->events[at].event->layers[layer].envelopes.size() ||
            point >= fev->events[at].event->layers[layer].envelopes[envelope].points.size())
            return 0;
        const auto &p = fev->events[at].event->layers[layer].envelopes[envelope].points[point];
        *x = p.x;
        *y = p.y;
        *curve = p.curve;
        return 1;
    }

    uint32_t dl_fev_definition_count(const dl_fev *fev)
    {
        return static_cast<uint32_t>(fev->project.soundDefinitions.size());
    }

    int dl_fev_definition(const dl_fev *fev, uint32_t at, dl_fev_definition_info *out)
    {
        if (at >= fev->project.soundDefinitions.size())
            return 0;
        const auto &d = fev->project.soundDefinitions[at];
        out->entries = static_cast<uint32_t>(d.entries.size());
        out->play_mode = 0;
        out->volume = 0;
        out->pitch = 0;
        out->volume_randomization = 0;
        out->pitch_randomization = 0;
        out->spawn_min = out->spawn_max = out->max_spawned = 0;
        for (std::size_t k = 0; k < 3; ++k)
            out->unknown1[k] = out->unknown2[k] = 0;
        if (d.templateIndex < fev->project.templates.size())
        {
            const auto &t = fev->project.templates[d.templateIndex];
            out->play_mode = t.playMode;
            out->volume = t.volume;
            out->pitch = t.pitch;
            out->volume_randomization = t.volumeRandomization;
            out->pitch_randomization = t.pitchRandomization;
            out->spawn_min = t.spawnMin;
            out->spawn_max = t.spawnMax;
            out->max_spawned = t.maxSpawned;
            for (std::size_t k = 0; k < 3; ++k)
            {
                out->unknown1[k] = t.unknown1[k];
                out->unknown2[k] = t.unknown2[k];
            }
        }
        return 1;
    }

    const char *dl_fev_definition_name(const dl_fev *fev, uint32_t at)
    {
        return at < fev->project.soundDefinitions.size() ? fev->project.soundDefinitions[at].name.c_str() : "";
    }

    uint32_t dl_fev_reverb_count(const dl_fev *fev)
    {
        return static_cast<uint32_t>(fev->project.reverbs.size());
    }

    const char *dl_fev_reverb_name(const dl_fev *fev, uint32_t at)
    {
        return at < fev->project.reverbs.size() ? fev->project.reverbs[at].name.c_str() : "";
    }

    int dl_fev_reverb(const dl_fev *fev, uint32_t at, dl_fev_reverb_info *out)
    {
        if (at >= fev->project.reverbs.size())
            return 0;
        const auto &r = fev->project.reverbs[at];
        out->room = r.room;
        out->room_hf = r.roomHF;
        out->reflections = r.reflections;
        out->reverb = r.reverb;
        out->room_lf = r.roomLF;
        out->room_rolloff = r.roomRolloff;
        out->decay_time = r.decayTime;
        out->decay_hf_ratio = r.decayHFRatio;
        out->reflect_delay = r.reflectDelay;
        out->reverb_delay = r.reverbDelay;
        out->diffusion = r.diffusion;
        out->density = r.density;
        out->hf_reference = r.hfReference;
        out->lf_reference = r.lfReference;
        return 1;
    }

    int dl_fev_entry(const dl_fev *fev, uint32_t definition, uint32_t entry, dl_fev_entry_info *out)
    {
        if (definition >= fev->project.soundDefinitions.size() ||
            entry >= fev->project.soundDefinitions[definition].entries.size())
            return 0;
        const auto &e = fev->project.soundDefinitions[definition].entries[entry];
        out->type = e.type;
        out->weight = e.weight;
        out->sample_index = e.sampleIndex;
        out->length_ms = e.lengthMs;
        return 1;
    }

    const char *dl_fev_entry_bank(const dl_fev *fev, uint32_t definition, uint32_t entry)
    {
        if (definition >= fev->project.soundDefinitions.size() ||
            entry >= fev->project.soundDefinitions[definition].entries.size())
            return "";
        return fev->project.soundDefinitions[definition].entries[entry].bank.c_str();
    }

    const char *dl_fev_entry_file(const dl_fev *fev, uint32_t definition, uint32_t entry)
    {
        if (definition >= fev->project.soundDefinitions.size() ||
            entry >= fev->project.soundDefinitions[definition].entries.size())
            return "";
        return fev->project.soundDefinitions[definition].entries[entry].file.c_str();
    }

    // -- FMOD sample banks

    dl_fsb *dl_fsb_open(const char *path)
    {
        return Guard([&]() -> dl_fsb * {
            auto bank = core::fsb::Bank::Open(PathOf(path));
            if (!bank)
            {
                Fail(std::string("not an FSB4 bank: ") + path);
                return nullptr;
            }
            return new dl_fsb{std::move(*bank)};
        });
    }

    void dl_fsb_free(dl_fsb *bank)
    {
        delete bank;
    }

    uint32_t dl_fsb_count(const dl_fsb *bank)
    {
        return static_cast<uint32_t>(bank->bank.Samples().size());
    }

    int32_t dl_fsb_find(const dl_fsb *bank, const char *name)
    {
        const auto *s = bank->bank.Find(name);
        return s ? static_cast<int32_t>(s - bank->bank.Samples().data()) : -1;
    }

    const char *dl_fsb_name(const dl_fsb *bank, uint32_t at)
    {
        return at < bank->bank.Samples().size() ? bank->bank.Samples()[at].name.c_str() : "";
    }

    int dl_fsb_sample(const dl_fsb *bank, uint32_t at, dl_fsb_sample_info *out)
    {
        if (at >= bank->bank.Samples().size())
            return 0;
        const auto &s = bank->bank.Samples()[at];
        out->frames = s.frames;
        out->size = s.size;
        out->rate = s.rate;
        out->channels = s.channels;
        out->mode = s.mode;
        out->codec = static_cast<uint32_t>(s.codec);
        out->loop_start = s.loopStart;
        out->loop_end = s.loopEnd;
        out->min_distance = s.minDistance;
        out->max_distance = s.maxDistance;
        out->sync_points = static_cast<uint32_t>(s.syncPoints.size());
        return 1;
    }

    uint32_t dl_fsb_sync_point(const dl_fsb *bank, uint32_t at, uint32_t point)
    {
        if (at >= bank->bank.Samples().size() || point >= bank->bank.Samples()[at].syncPoints.size())
            return 0;
        return bank->bank.Samples()[at].syncPoints[point];
    }

    // A sample's bytes as stored: the size written (the size alone when `out` is null), or -1.
    int64_t dl_fsb_read(const dl_fsb *bank, uint32_t at, uint8_t *out, size_t capacity)
    {
        if (at >= bank->bank.Samples().size())
            return -1;
        const auto &s = bank->bank.Samples()[at];
        if (!out)
            return s.size;
        return Guard([&]() -> int64_t {
            const auto bytes = bank->bank.Read(s);
            if (!bytes || bytes->size() > capacity)
                return -1;
            std::memcpy(out, bytes->data(), bytes->size());
            return static_cast<int64_t>(bytes->size());
        });
    }

    // A sample of IMA ADPCM decoded to 16-bit PCM, channels interleaved: the frames written, or -1.
    int64_t dl_fsb_decode_ima(const dl_fsb *bank, uint32_t at, int16_t *out, size_t capacity_samples)
    {
        if (at >= bank->bank.Samples().size())
            return -1;
        const auto &s = bank->bank.Samples()[at];
        return Guard([&]() -> int64_t {
            const auto bytes = bank->bank.Read(s);
            if (!bytes)
                return -1;
            const auto pcm = core::fsb::DecodeIma(*bytes, s.frames, s.channels);
            if (!pcm || pcm->size() > capacity_samples)
                return -1;
            std::memcpy(out, pcm->data(), pcm->size() * sizeof(std::int16_t));
            return static_cast<int64_t>(pcm->size() / (s.channels ? s.channels : 1));
        });
    }

} // extern "C"

// -- A saved game of the original (core's savegame::Read), as the views of daolib_shim.h

namespace
{

namespace sv = dao::core::savegame;

// What the views point into: the strings, lists and byte runs a view holds, kept until the arena goes.
class Arena
{
  public:
    const char *Str(std::wstring_view wide)
    {
        return Keep(Utf8(wide));
    }

    const char *Str(const std::string &utf8)
    {
        return Keep(utf8);
    }

    // The elements of a list, kept; null for none.
    template <class T> const T *Hold(std::vector<T> &&list)
    {
        if (list.empty())
            return nullptr;
        auto held = std::make_shared<std::vector<T>>(std::move(list));
        keep_.push_back(held);
        return held->data();
    }

    // A list's pointer and its count set in a view.
    template <class T> void Set(const T *&at, uint32_t &count, std::vector<T> &&list)
    {
        count = static_cast<uint32_t>(list.size());
        at = Hold(std::move(list));
    }

    // A list of strings.
    void Set(const char *const *&at, uint32_t &count, const std::vector<std::wstring> &list)
    {
        std::vector<const char *> out;
        for (const auto &s : list)
            out.push_back(Str(s));
        count = static_cast<uint32_t>(out.size());
        at = Hold(std::move(out));
    }

  private:
    const char *Keep(std::string text)
    {
        auto held = std::make_shared<std::string>(std::move(text));
        keep_.push_back(held);
        return held->c_str();
    }

    std::vector<std::shared_ptr<void>> keep_;
};

template <class T, class U> std::vector<T> Cast(const std::vector<U> &list)
{
    std::vector<T> out;
    out.reserve(list.size());
    for (const auto &v : list)
        out.push_back(static_cast<T>(v));
    return out;
}

void Put(float (&to)[3], const sv::Vec3 &v)
{
    to[0] = v.x;
    to[1] = v.y;
    to[2] = v.z;
}

void Put(float (&to)[4], const sv::Quat &q)
{
    to[0] = q.x;
    to[1] = q.y;
    to[2] = q.z;
    to[3] = q.w;
}

dl_sv_data Data(Arena &a, const sv::DataArrays &d)
{
    dl_sv_data out{};
    a.Set(out.ints, out.int_count, std::vector<std::int32_t>(d.ints));
    a.Set(out.floats, out.float_count, std::vector<float>(d.floats));
    a.Set(out.bools, out.bool_count, std::vector<std::uint8_t>(d.bools));
    a.Set(out.objects, out.object_count, std::vector<std::uint32_t>(d.objects));
    a.Set(out.strings, out.string_count, d.strings);
    std::vector<float> flat;
    for (const auto &v : d.vectors)
        flat.insert(flat.end(), {v.x, v.y, v.z});
    out.vector_count = static_cast<uint32_t>(d.vectors.size());
    out.vectors = a.Hold(std::move(flat));
    std::vector<float> quats;
    for (const auto &q : d.quaternions)
        quats.insert(quats.end(), {q.x, q.y, q.z, q.w});
    out.quaternion_count = static_cast<uint32_t>(d.quaternions.size());
    out.quaternions = a.Hold(std::move(quats));
    return out;
}

dl_sv_command Command(Arena &a, const sv::Command &c)
{
    dl_sv_command out{};
    out.type = c.commandId;
    out.is_static = c.isStatic;
    out.player_issued = c.playerIssued;
    out.data = Data(a, c.data);
    return out;
}

// An object's queued commands and the one under way (its action queue's current command and sub-actions).
template <class View> void Commands(Arena &a, const std::vector<sv::Command> &commands,
                                    const std::optional<sv::ActionQueue> &queue, View &o)
{
    const dl_sv_command *&at = o.commands;
    uint32_t &count = o.command_count;
    const dl_sv_command *&current = o.current_command;
    o.has_action_queue = queue.has_value();
    if (queue)
    {
        std::vector<dl_sv_subaction> subs;
        for (const auto &s : queue->subactions)
        {
            dl_sv_subaction one{};
            one.id = s.id;
            one.flag = s.coreSubaction;
            one.interruptable = s.coreInterruptable;
            one.time_index = s.timeIndex;
            one.last_time_index = s.lastTimeIndex;
            one.length = s.length;
            one.start_time = s.startTime;
            one.data = Data(a, s.data);
            subs.push_back(one);
        }
        a.Set(o.subactions, o.subaction_count, std::move(subs));
    }
    std::vector<dl_sv_command> out;
    for (const auto &c : commands)
        out.push_back(Command(a, c));
    a.Set(at, count, std::move(out));
    current = nullptr;
    if (queue && queue->current)
        current = a.Hold(std::vector<dl_sv_command>{Command(a, *queue->current)});
}

dl_sv_tactic_entry TacticEntry(Arena &a, const sv::TacticEntry &e)
{
    dl_sv_tactic_entry out{};
    out.target_object = e.targetObject;
    out.condition_object = e.conditionObject;
    out.enabled = e.enabled;
    out.target = e.target;
    out.condition = e.condition;
    out.command = e.command;
    out.command_param = e.commandParam;
    out.item_tag = a.Str(e.commandItemTag);
    out.item_resref = a.Str(e.commandItemResRef);
    return out;
}

std::vector<dl_sv_tactic_entry> TacticEntries(Arena &a, const std::vector<sv::TacticEntry> &entries)
{
    std::vector<dl_sv_tactic_entry> out;
    for (const auto &e : entries)
        out.push_back(TacticEntry(a, e));
    return out;
}

const dl_sv_tactics *TacticsView(Arena &a, const sv::Tactics &t)
{
    dl_sv_tactics out{};
    out.enabled = t.enabled;
    out.dirty = t.dirty;
    out.preset_type = t.presetType;
    out.preset_index = t.presetIndex;
    a.Set(out.entries, out.entry_count, TacticEntries(a, t.entries));
    a.Set(out.preset_list, out.preset_count, std::vector<std::uint8_t>(t.presetList));
    std::vector<dl_sv_tactic_list> custom;
    for (const auto &list : t.custom)
    {
        dl_sv_tactic_list one{};
        a.Set(one.entries, one.entry_count, TacticEntries(a, list));
        custom.push_back(one);
    }
    a.Set(out.custom, out.custom_count, std::move(custom));
    return a.Hold(std::vector<dl_sv_tactics>{out});
}

void Vars(Arena &a, const std::vector<sv::Variable> &vars, const dl_sv_var *&at, uint32_t &count)
{
    std::vector<dl_sv_var> out;
    for (const auto &v : vars)
    {
        dl_sv_var one{};
        one.name = a.Str(v.name);
        one.kind = static_cast<int32_t>(v.value.index());
        one.text = "";
        switch (v.value.index())
        {
        case 0:
            one.int_value = std::get<0>(v.value);
            break;
        case 1:
            one.float_value = std::get<1>(v.value);
            break;
        case 2:
            one.text = a.Str(std::get<2>(v.value));
            break;
        case 3:
            one.object_value = std::get<3>(v.value).id;
            break;
        default:
            one.text = a.Str(std::get<4>(v.value).name);
            break;
        }
        out.push_back(one);
    }
    a.Set(at, count, std::move(out));
}

void Effects(Arena &a, const std::vector<sv::Effect> &effects, const dl_sv_effect *&at, uint32_t &count)
{
    std::vector<dl_sv_effect> out;
    for (const auto &e : effects)
    {
        dl_sv_effect one{};
        one.id = e.id;
        one.type = e.type;
        one.duration_type = e.durationType;
        one.duration = e.duration;
        one.time_index = e.timeIndex;
        one.animation = e.animation;
        one.priority = e.Priority();
        one.creator = e.creator;
        one.ability = e.abilityId;
        one.flags = e.flags;
        one.engine = Data(a, e.engineData);
        one.data = Data(a, e.data);
        out.push_back(one);
    }
    a.Set(at, count, std::move(out));
}

void Items(Arena &a, const std::vector<sv::Item> &items, const dl_sv_item *&at, uint32_t &count)
{
    std::vector<dl_sv_item> out;
    for (const auto &i : items)
    {
        dl_sv_item one{};
        one.id = i.id.value_or(0);
        one.template_resref = a.Str(i.templateResRef.value_or(L""));
        one.tag = a.Str(i.tag.value_or(L""));
        Put(one.position, i.position.value_or(sv::Vec3{}));
        one.cost = i.cost.value_or(0);
        one.base_cost = i.baseCost.value_or(0);
        one.stack = i.stackSize.value_or(0);
        one.ability = static_cast<int32_t>(i.abilityId.value_or(0));
        a.Set(one.properties, one.property_count, std::vector<std::int32_t>(i.properties));
        a.Set(one.powers, one.power_count, std::vector<std::int32_t>(i.propertyPowers));
        a.Set(one.property_effects, one.property_effect_count, std::vector<std::int32_t>(i.propertyEffectIds));
        a.Set(one.property_vfx, one.property_vfx_count, std::vector<std::int32_t>(i.propertyVfxIds));
        one.has_current_vfx_property = i.currentVfxPropertyId.has_value();
        one.current_vfx_property = i.currentVfxPropertyId.value_or(0);
        one.has_current_vfx_power = i.currentVfxPropertyPower.has_value();
        one.current_vfx_power = static_cast<int32_t>(i.currentVfxPropertyPower.value_or(0));
        one.has_heraldry = i.field16237.has_value();
        one.heraldry = i.field16237.value_or(0);
        a.Set(one.subitems, one.subitem_count, i.subitemResRefs);
        one.crafting_recipe = i.craftingRecipeId.value_or(0);
        one.droppable = i.droppable.value_or(0);
        one.damaged = i.damaged.value_or(0);
        one.irremovable = i.irremovable.value_or(0);
        one.indestructible = i.indestructible.value_or(0);
        one.stealable = i.stealable.value_or(0);
        one.infinite = i.infinite.value_or(0);
        one.plot = i.plot.value_or(0);
        one.material = i.materialType.value_or(0);
        Vars(a, i.variables, one.vars, one.var_count);
        Effects(a, i.effects, one.effects, one.effect_count);
        out.push_back(one);
    }
    a.Set(at, count, std::move(out));
}

void Stats(Arena &a, const std::vector<sv::Stat> &stats, const dl_sv_stat *&at, uint32_t &count)
{
    std::vector<dl_sv_stat> out;
    for (const auto &s : stats)
    {
        dl_sv_stat one{};
        one.property = s.index;
        one.base = s.base.value_or(0.0f);
        one.modifier = s.modifier.value_or(0.0f);
        one.has_current = s.current.has_value();
        one.current = s.current.value_or(0.0f);
        one.has_regen = s.regen.has_value();
        one.regen = s.regen.value_or(0);
        one.has_combat_regen = s.combatRegen.has_value();
        one.combat_regen = s.combatRegen.value_or(0);
        out.push_back(one);
    }
    a.Set(at, count, std::move(out));
}

dl_sv_creature Creature(Arena &a, const sv::Creature &c)
{
    dl_sv_creature o{};
    o.plot_giver = c.plotGiver.value_or(0);
    o.id = c.id.value_or(0);
    o.template_resref = a.Str(c.templateResRef.value_or(L""));
    o.tag = a.Str(c.tag.value_or(L""));
    Put(o.position, c.position.value_or(sv::Vec3{}));
    Put(o.orientation, c.orientation.value_or(sv::Quat{}));
    o.active = c.active.value_or(0);
    // SavegamePartyMembers (16203) is the creature's follower state, GetFollowerState's answer (DAOLib
    // dev/SAVE_WRITER.md, 0x006B25D8), carried as it is: 1 ACTIVE and 7 LOCKEDACTIVE are in the party; 2 AVAILABLE
    // (the camp's) and the other states are in the pool only.
    o.follower_state = c.partyMembers.value_or(0);
    o.event_script = a.Str(c.eventScript.value_or(L""));
    o.has_name_strref = c.nameStrref && *c.nameStrref != sv::kNoStrref;
    o.name_strref = o.has_name_strref ? *c.nameStrref : 0;
    o.name = a.Str(c.nameText.value_or(L""));
    o.immortal = c.immortal.value_or(0);
    o.plot = c.plot.value_or(0);
    o.group = static_cast<int32_t>(c.groupId.value_or(0));
    o.team = c.teamId.value_or(-1);
    o.race = c.race.value_or(0);
    o.rank = static_cast<int32_t>(c.rank.value_or(0));
    o.importance = c.importance.value_or(0);
    o.no_perm_death = c.noPermDeath.value_or(0);
    o.time_since_death = c.timeSinceDeath.value_or(0);
    o.has_no_perm_death = c.noPermDeath.has_value() ? 1 : 0;
    o.has_time_since_death = c.timeSinceDeath.has_value() ? 1 : 0;
    o.body_bag_id = c.bodybagId ? static_cast<int32_t>(*c.bodybagId) : -1;
    o.stealth = c.stealth.value_or(0);
    o.can_level_up = c.canLevelUp.value_or(0);
    o.controllable = c.controllable.value_or(0);
    o.interactive = c.interactive.value_or(0);
    o.trackable = c.trackable.value_or(0);
    o.non_party = c.nonPartyMembers.value_or(0) != 0;
    o.follower_substate = c.partySubstate.value_or(0);
    o.follower_locked = c.partyLocked.value_or(0);
    o.follower_follow = c.partyFollow.value_or(0);
    o.roam_radius = c.roamRadius.value_or(0.0f);
    Put(o.roam_center, c.roamCenter.value_or(sv::Vec3{}));
    o.pool_name = a.Str(c.poolName.value_or(L""));
    o.pool_available = c.poolAvailable ? static_cast<int32_t>(*c.poolAvailable) : -1;
    o.has_stats = c.stats.has_value();
    if (c.stats)
    {
        const auto &s = *c.stats;
        a.Set(o.spells, o.spell_count, Cast<std::int32_t>(s.spells));
        a.Set(o.talents, o.talent_count, Cast<std::int32_t>(s.talents));
        a.Set(o.skills, o.skill_count, Cast<std::int32_t>(s.skills));
        a.Set(o.modal_abilities, o.modal_ability_count, std::vector<std::int32_t>(s.modalAbilities));
        Stats(a, s.stats, o.stats, o.stat_count);
        Stats(a, s.heroicStats, o.heroic_stats, o.heroic_stat_count);
        Stats(a, s.heroicPartyStats, o.heroic_party_stats, o.heroic_party_stat_count);
        std::vector<dl_sv_quickslot> slots;
        for (std::size_t bar = 0; bar < s.quickslots.size(); ++bar)
            for (const auto &q : s.quickslots[bar])
                slots.push_back({static_cast<int32_t>(q.ability), a.Str(q.itemTag), a.Str(q.templateResRef),
                                 static_cast<int32_t>(q.number.value_or(0)), static_cast<uint8_t>(q.number.has_value()),
                                 static_cast<int32_t>(bar)});
        a.Set(o.quickslots, o.quickslot_count, std::move(slots));
        o.has_quickbar = s.hasQuickbar;
        o.current_quickbar = static_cast<int32_t>(s.currentQbar.value_or(0));
        o.quickbar_locked = s.lockQbar.value_or(0) != 0;
        o.auto_level_up = static_cast<uint8_t>(s.autoLevelUp.value_or(0));
        o.module_names = a.Str(s.field16339.value_or(L""));
        o.module_overrides = a.Str(s.field16340.value_or(L""));
    }
    o.morph_name = "";
    if (c.appearance)
    {
        const auto &p = *c.appearance;
        o.has_appearance_type = p.type.has_value();
        o.appearance_type = p.type.value_or(0);
        o.has_appearance_gender = p.gender.has_value();
        o.appearance_gender = p.gender.value_or(0);
        o.has_appearance_original = p.originalType.has_value();
        o.appearance_original = p.originalType.value_or(0);
        o.gore = p.gore.value_or(0.0f);
        o.decapitated = p.decapitated.value_or(0);
        if (p.heraldryVariation)
            a.Set(o.heraldry, o.heraldry_count, std::vector<std::uint8_t>(*p.heraldryVariation));
        o.morph_name = a.Str(p.morphName.value_or(L""));
    }
    o.equipment_set = static_cast<int32_t>(c.activeSet.value_or(0));
    static const std::vector<sv::Item> none;
    Items(a, c.equipment ? *c.equipment : none, o.equipment, o.equipment_count);
    Items(a, c.backpack ? *c.backpack : none, o.backpack, o.backpack_count);
    Items(a, c.plotItems ? *c.plotItems : none, o.plot_items, o.plot_item_count);
    o.money = c.money.value_or(0);
    Effects(a, c.effects, o.effects, o.effect_count);
    Vars(a, c.variables, o.vars, o.var_count);
    o.morph_size = static_cast<uint32_t>(c.playerMorph.size());
    o.morph = a.Hold(std::vector<std::uint8_t>(c.playerMorph));
    o.sound_set = a.Str(c.playerSoundSet.value_or(L""));
    if (c.classRanks)
    {
        std::vector<std::int32_t> pairs;
        for (const auto &r : *c.classRanks)
            pairs.insert(pairs.end(), {static_cast<std::int32_t>(r.classId), static_cast<std::int32_t>(r.rank)});
        o.class_rank_count = static_cast<uint32_t>(c.classRanks->size());
        o.class_ranks = a.Hold(std::move(pairs));
    }
    Commands(a, c.commands, c.actionQueue, o);
    // The engine reads the table only when SavegameTacticsHasTable is not 0 (0x006BECBF).
    if (c.tactics && c.tacticsHasTable.value_or(0) != 0)
        o.tactics = TacticsView(a, *c.tactics);
    // ItemsScaled (+0xCC4): saved 0x006B2825, loaded 0x006BEDE5, 0 in the creature's constructor (DAOLib dev/ITEMS.md).
    o.items_scaled = c.itemsScaled.value_or(0);
    if (c.portrait && c.portrait->distance)
    {
        const auto &p = *c.portrait;
        o.has_portrait = 1;
        const sv::Opt<float> *fields[7] = {&p.pitch, &p.yaw, &p.tint, &p.expression, &p.distance, &p.positionH, &p.positionV};
        for (int i = 0; i < 7; ++i)
            o.portrait[i] = fields[i]->value_or(0.0f);
    }
    return o;
}

dl_sv_placeable Placeable(Arena &a, const sv::Placeable &p)
{
    dl_sv_placeable o{};
    o.plot_giver = p.plotGiver.value_or(0);
    o.id = p.id.value_or(0);
    o.template_resref = a.Str(p.templateResRef.value_or(L""));
    o.tag = a.Str(p.tag.value_or(L""));
    Put(o.position, p.position.value_or(sv::Vec3{}));
    Put(o.orientation, p.orientation.value_or(sv::Quat{}));
    o.state = p.state.value_or(0);
    o.useable = p.useable.value_or(0);
    o.active = p.active.value_or(0);
    o.immortal = p.immortal.value_or(0);
    o.plot = p.plot.value_or(0);
    o.health = static_cast<float>(p.health.value_or(0));
    o.max_health = static_cast<float>(p.maxHealth.value_or(0));
    o.event_script = a.Str(p.eventScript.value_or(L""));
    Items(a, p.items, o.items, o.item_count);
    o.has_max_items = p.maxItems.has_value();
    o.max_items = p.maxItems.value_or(0);
    o.treasure_group = p.treasureGroup.value_or(0);
    o.rank = p.rank.value_or(0);
    o.team = p.teamId.value_or(-1);
    o.pick_lock = p.pickLock.value_or(0);
    o.trap_detected = p.trapDetected.value_or(0);
    o.has_detect_check = p.detectCheck.has_value();
    o.detect_check = p.detectCheck.value_or(0);
    o.has_disarm_check = p.disarmCheck.has_value();
    o.disarm_check = p.disarmCheck.value_or(0);
    o.has_name_strref = p.nameStrref && *p.nameStrref != sv::kNoStrref;
    o.name_strref = o.has_name_strref ? *p.nameStrref : 0;
    o.body_bag = p.isBodybag.value_or(0);
    o.lootable_object = p.lootableObjectId ? static_cast<int32_t>(*p.lootableObjectId) : -1;
    o.lootable_appearance = p.lootableCreatureAppearanceType ? static_cast<int32_t>(*p.lootableCreatureAppearanceType) : -1;
    o.has_interaction_radius = p.interactionRadius.has_value();
    o.interaction_radius = p.interactionRadius.value_or(0.0f);
    Effects(a, p.effects, o.effects, o.effect_count);
    Vars(a, p.variables, o.vars, o.var_count);
    Commands(a, p.commands, p.actionQueue, o);
    return o;
}

dl_sv_sound SoundView(Arena &a, const sv::Sound &s)
{
    dl_sv_sound o{};
    o.id = s.id;
    o.tag = a.Str(s.soundTag.empty() ? s.tag : s.soundTag);
    o.name = a.Str(s.name);
    Put(o.position, s.soundPosition);
    Put(o.orientation, s.soundOrientation);
    o.active = s.active;
    o.volume = s.volume;
    o.pitch = s.pitch;
    o.fade_in = s.fadeIn;
    o.fade_out = s.fadeOut;
    o.max_distance_mult = s.maxDistanceMult;
    o.cone_inside = s.coneInside;
    o.cone_outside = s.coneOutside;
    o.cone_volume = s.coneVolume;
    o.priority = s.priority;
    o.occludable = s.occludable;
    return o;
}

void Sounds(Arena &a, const std::vector<sv::Sound> &list, const dl_sv_sound *&at, uint32_t &count)
{
    std::vector<dl_sv_sound> out;
    for (const auto &s : list)
        out.push_back(SoundView(a, s));
    a.Set(at, count, std::move(out));
}

dl_sv_trigger Trigger(Arena &a, const sv::Trigger &t)
{
    dl_sv_trigger o{};
    o.id = t.id.value_or(0);
    o.kind = a.Str(t.label);
    o.template_resref = a.Str(t.templateResRef.value_or(L""));
    o.tag = a.Str(t.tag.value_or(L""));
    Put(o.position, t.position.value_or(sv::Vec3{}));
    Put(o.orientation, t.orientation.value_or(sv::Quat{}));
    o.active = t.active.value_or(0);
    o.event_script = a.Str(t.eventScript.value_or(L""));
    // SavegameAreaTriggerGeometry (16101), a list of vec3: each point less the trigger's Position (the writer 0x00799E10;
    // the loader 0x0079A7E0 adds it back), x, y and z of each.
    std::vector<float> xyz;
    for (const auto &g : t.geometry)
        xyz.insert(xyz.end(), {g.x, g.y, g.z});
    o.point_count = static_cast<uint32_t>(t.geometry.size());
    o.geometry = a.Hold(std::move(xyz));
    Vars(a, t.variables, o.vars, o.var_count);
    Commands(a, t.commands, t.actionQueue, o);
    o.has_reverb = t.reverbPreset.has_value();
    o.reverb = a.Str(t.reverbPreset.value_or(L""));
    Sounds(a, t.sounds, o.sounds, o.sound_count);
    o.has_music = t.musicEnterState || t.musicExitState || t.musicEnterDelay || t.musicExitDelay;
    o.music_enter_state = t.musicEnterState.value_or(0);
    o.music_exit_state = t.musicExitState.value_or(0);
    o.music_enter_delay = t.musicEnterDelay.value_or(0.0F);
    o.music_exit_delay = t.musicExitDelay.value_or(0.0F);
    // The class (16112, not the struct's label: core's Trigger::KindOf): an absent one reads 0 (the default at 0x00687B9D),
    // a plain trigger, as does one past 5 (CCTrigger::Create 0x0067A690's default case).
    o.type = static_cast<int32_t>(t.KindOf());
    return o;
}

dl_sv_aoe AoeView(Arena &a, const sv::AreaOfEffect &e)
{
    dl_sv_aoe o{};
    o.id = e.id.value_or(0xFFFFFFFFu);
    Put(o.position, e.position.value_or(sv::Vec3{}));
    Put(o.orientation, e.orientation.value_or(sv::Quat{}));
    o.event_script = a.Str(e.eventScript.value_or(L""));
    o.tag = a.Str(e.tag.value_or(L""));
    o.row = e.aoeId.value_or(0);
    o.shape = e.shape.value_or(0);
    o.radius = e.radius.value_or(0.0f);
    o.width = e.width.value_or(0.0f);
    o.length = e.length.value_or(0.0f);
    o.creator = e.creator.value_or(-1);
    o.duration_ms = e.duration.value_or(0);
    o.duration_type = e.durationType.value_or(0);
    o.linked = e.linked.value_or(0);
    o.ability = e.abilityId.value_or(0);
    // An absent Flags reads the AbilityID (DAOLib dev/SAVE_WRITER.md, "AOEs": the loader's quirk).
    o.flags = e.flags.value_or(o.ability);
    o.stationary = e.stationary.value_or(0);
    return o;
}

dl_sv_waypoint Waypoint(Arena &a, const sv::Waypoint &w)
{
    dl_sv_waypoint o{};
    o.id = w.id.value_or(0);
    o.tag = a.Str(w.tag.value_or(L""));
    Put(o.position, w.position.value_or(sv::Vec3{}));
    Put(o.orientation, w.orientation.value_or(sv::Quat{}));
    o.active = w.active.value_or(0);
    o.has_map_note = w.mapNote.value_or(0) != 0;
    o.map_note_enabled = w.mapNoteEnabled.value_or(0);
    o.map_note_type = static_cast<int32_t>(w.mapNoteType.value_or(0));
    o.map_note_text = w.mapNoteTextStrref.value_or(sv::kNoStrref);
    return o;
}

dl_sv_store StoreView(Arena &a, const sv::Store &s)
{
    dl_sv_store o{};
    o.id = s.id.value_or(0);
    o.template_resref = a.Str(s.templateResRef.value_or(L""));
    o.tag = a.Str(s.tag.value_or(L""));
    Put(o.position, s.position.value_or(sv::Vec3{}));
    o.event_script = a.Str(s.eventScript.value_or(L""));
    const auto opt = [](const sv::Opt<std::int32_t> &v, int32_t &has, int32_t &value) {
        has = v.has_value();
        value = v.value_or(0);
    };
    opt(s.markUp, o.has_markup, o.markup);
    opt(s.markDown, o.has_markdown, o.markdown);
    opt(s.gold, o.has_gold, o.gold);
    opt(s.maxBuyPrice, o.has_max_buy_price, o.max_buy_price);
    opt(s.maxItems, o.has_max_items, o.max_items);
    a.Set(o.will_not_buy, o.will_not_buy_count, std::vector<std::uint32_t>(s.willNotBuy));
    a.Set(o.will_only_buy, o.will_only_buy_count, std::vector<std::uint32_t>(s.willOnlyBuy));
    Items(a, s.items, o.items, o.item_count);
    return o;
}

dl_sv_area AreaView(Arena &a, const sv::Area &area)
{
    dl_sv_area o{};
    o.tag = a.Str(area.tag);
    o.id = area.id;
    std::vector<dl_sv_placeable> placeables;
    for (const auto &p : area.placeables)
        placeables.push_back(Placeable(a, p));
    a.Set(o.placeables, o.placeable_count, std::move(placeables));
    std::vector<dl_sv_creature> creatures;
    for (const auto &c : area.creatures)
        creatures.push_back(Creature(a, c));
    a.Set(o.creatures, o.creature_count, std::move(creatures));
    std::vector<dl_sv_trigger> triggers;
    for (const auto &t : area.triggers)
        triggers.push_back(Trigger(a, t));
    a.Set(o.triggers, o.trigger_count, std::move(triggers));
    std::vector<dl_sv_waypoint> waypoints;
    for (const auto &w : area.waypoints)
        waypoints.push_back(Waypoint(a, w));
    a.Set(o.waypoints, o.waypoint_count, std::move(waypoints));
    a.Set(o.rooms_viewed, o.room_viewed_count, Cast<std::uint32_t>(area.roomsViewed));
    Effects(a, area.effects, o.effects, o.effect_count);
    Vars(a, area.variables, o.vars, o.var_count);
    std::vector<dl_sv_store> stores;
    for (const auto &s : area.stores)
        stores.push_back(StoreView(a, s));
    a.Set(o.stores, o.store_count, std::move(stores));
    Sounds(a, area.sounds, o.sounds, o.sound_count);
    std::vector<dl_sv_aoe> aoes;
    for (const auto &e : area.aoes)
        aoes.push_back(AoeView(a, e));
    a.Set(o.aoes, o.aoe_count, std::move(aoes));
    a.Set(o.explored, o.explored_size, std::vector<std::uint8_t>(area.map.bits));
    o.min_creature_importance = area.minCreatureImportance;
    o.has_min_creature_importance = 1;
    // The engine takes each of the save's lists whole (CCArea::ReadFromSave 0x006882C0).
    o.whole = 1;
    return o;
}

void Quests(Arena &a, const std::vector<sv::Quest> &quests, const dl_sv_quest *&at, uint32_t &count)
{
    std::vector<dl_sv_quest> out;
    for (const auto &q : quests)
    {
        dl_sv_quest one{};
        one.resref = a.Str(q.resRef);
        one.parent = a.Str(q.parentPlot);
        one.group = a.Str(q.group);
        one.completed = q.completed;
        one.has_title = q.titleStrref != sv::kNoStrref;
        one.title = q.titleStrref;
        one.has_text = q.textStrref != sv::kNoStrref;
        one.text = q.textStrref;
        one.updated = q.updated;
        one.area_tag = a.Str(q.areaTag);
        one.offer_id = a.Str(q.offerId);
        out.push_back(one);
    }
    a.Set(at, count, std::move(out));
}

dl_sv_campaign CampaignView(Arena &a, const sv::Campaign &c)
{
    dl_sv_campaign o{};
    o.id = c.id;
    o.resource = a.Str(c.resource);
    o.creature_time_before_decay = c.creatureTimeBeforeDecay;
    Vars(a, c.variables, o.vars, o.var_count);
    o.entry_area = a.Str(c.entryArea);
    o.entry_area_list = a.Str(c.entryAreaList);
    Put(o.entry_position, c.entryPosition);
    Put(o.entry_orientation, c.entryOrientation);
    std::vector<dl_sv_group> groups;
    for (const auto &g : c.groups)
    {
        dl_sv_group one{};
        one.id = static_cast<int32_t>(g.id);
        a.Set(one.hostiles, one.hostile_count, Cast<std::int32_t>(g.hostiles));
        groups.push_back(one);
    }
    a.Set(o.groups, o.group_count, std::move(groups));
    Quests(a, c.journal.active, o.active, o.active_count);
    Quests(a, c.journal.completed, o.completed, o.completed_count);
    Quests(a, c.journal.orphans, o.bare, o.bare_count);
    o.journal_marked = a.Str(c.journal.activeResRef);
    o.journal_story_text = c.journal.storyTextStrref;
    std::vector<dl_sv_destination> destinations;
    for (const auto &d : c.journal.plotDestinations)
    {
        dl_sv_destination one{};
        one.tag = a.Str(d.tag);
        a.Set(one.guids, one.guid_count, d.guids);
        destinations.push_back(one);
    }
    a.Set(o.destinations, o.destination_count, std::move(destinations));
    std::vector<dl_sv_conversation> conversations;
    for (const auto &conv : c.journal.conversations)
    {
        std::vector<dl_sv_conv_line> lines;
        for (const auto &l : conv)
            lines.push_back({l.speaker, l.text, l.reply});
        dl_sv_conversation one{};
        a.Set(one.lines, one.line_count, std::move(lines));
        conversations.push_back(one);
    }
    a.Set(o.conversations, o.conversation_count, std::move(conversations));
    std::vector<dl_sv_journal_group> journalGroups;
    for (const auto &g : c.journal.groups)
        journalGroups.push_back({a.Str(g.resRef), g.priority, g.openInCurrent, g.openInCompleted});
    a.Set(o.journal_groups, o.journal_group_count, std::move(journalGroups));
    std::vector<dl_sv_ambient> ambient;
    for (const auto &d : c.ambientDialogs)
        ambient.push_back({d.owner, d.speaker, a.Str(d.resRef), d.line});
    a.Set(o.ambient, o.ambient_count, std::move(ambient));
    std::vector<dl_sv_plot_action> actions;
    for (const auto &p : c.plotActions.list)
        actions.push_back({p.id, p.state, p.count.value_or(0), p.updated});
    a.Set(o.plot_actions, o.plot_action_count, std::move(actions));
    o.plot_actions_enabled = c.plotActions.enabled != 0;
    o.plot_actions_set = c.plotActions.currentSet;
    o.world_map = a.Str(c.worldMap.primaryMap);
    o.world_map_secondary = a.Str(c.worldMap.secondaryMap);
    o.world_map_gui = static_cast<int32_t>(c.worldMap.guiStatus);
    o.world_map_last_pin = c.worldMap.lastPinClicked;
    std::vector<dl_sv_pin> pins;
    for (const auto &m : c.worldMap.maps)
        for (const auto &p : m.pins)
            pins.push_back({a.Str(m.tag), a.Str(p.tag), p.state, p.activatedPreviously != 0 ? 1 : 0,
                            p.recentlyActivated == 1 ? 1 : 0, p.nameText.empty() ? 0xFFFFFFFFu : p.nameStrref,
                            p.lastState});
    a.Set(o.pins, o.pin_count, std::move(pins));
    std::vector<dl_sv_wm_map> maps;
    for (const auto &m : c.worldMap.maps)
    {
        dl_sv_wm_map v{};
        v.tag = a.Str(m.tag);
        v.player = a.Str(m.playerLocation);
        const auto points = [](const std::vector<std::pair<float, float>> &path) {
            std::vector<dl_sv_point> out;
            for (const auto &[x, y] : path)
                out.push_back({x, y});
            return out;
        };
        a.Set(v.before, v.before_count, points(m.travelPathBefore));
        a.Set(v.after, v.after_count, points(m.travelPathAfter));
        maps.push_back(v);
    }
    a.Set(o.maps, o.map_count, std::move(maps));
    return o;
}

dl_sv_party PartyView(Arena &a, const sv::Party &p)
{
    dl_sv_party o{};
    o.id = p.id;
    std::vector<dl_sv_creature> pool;
    for (const auto &c : p.pool)
        pool.push_back(Creature(a, c));
    a.Set(o.pool, o.pool_count, std::move(pool));
    static const std::vector<sv::Item> none;
    Items(a, p.backpack ? *p.backpack : none, o.backpack, o.backpack_count);
    Items(a, p.plotItems ? *p.plotItems : none, o.plot_items, o.plot_item_count);
    o.money = p.money.value_or(0);
    o.has_max_items = p.maxItems.has_value();
    o.max_items = p.maxItems.value_or(0);
    if (p.craftingRecipes)
        a.Set(o.recipes, o.recipe_count, std::vector<std::int32_t>(*p.craftingRecipes));
    o.selected = p.selectedCharacter == sv::kNoObject ? 0 : p.selectedCharacter;
    o.leader = p.leader.value_or(0);
    std::vector<dl_sv_approval> approvals;
    for (const auto &r : p.approvals)
        approvals.push_back({static_cast<int32_t>(r.id), r.level, r.descStrref});
    a.Set(o.approvals, o.approval_count, std::move(approvals));
    o.hold_positions = p.holdPositions.value_or(0);
    o.run_in_drive_mode = p.runInDriveMode.value_or(0);
    o.quickbar_locked = p.quickbarLocked.value_or(0);
    o.auto_level_default = p.autoLevelDefault.value_or(0);
    o.has_hold_positions = p.holdPositions.has_value();
    o.has_run_in_drive_mode = p.runInDriveMode.has_value();
    o.has_quickbar_locked = p.quickbarLocked.has_value();
    o.has_auto_level_default = p.autoLevelDefault.has_value();
    o.picker_gui_status = static_cast<int32_t>(p.pickerGuiStatus);
    std::vector<dl_sv_plot> plots;
    for (const auto &e : p.plots)
        plots.push_back({a.Str(e.guid), {e.flags[0], e.flags[1], e.flags[2], e.flags[3]}});
    a.Set(o.plots, o.plot_count, std::move(plots));
    a.Set(o.seen_lines, o.seen_line_count, std::vector<std::uint32_t>(p.seenLines));
    a.Set(o.unread_codex, o.unread_codex_count, p.unreadCodex);
    o.backpack_sort = p.backpackSort.value_or(0);
    o.quickbar_expand = p.qbarExpansion.value_or(0.0f);
    std::vector<dl_sv_stored_item> stored;
    for (const auto &s : p.itemStorage)
        stored.push_back({s.item, s.owner, s.slot, s.weaponSet});
    a.Set(o.stored_items, o.stored_item_count, std::move(stored));
    a.Set(o.new_items, o.new_item_count, std::vector<std::uint32_t>(p.newItems));
    return o;
}

} // namespace

struct dl_save
{
    sv::Save save;
    Arena arena;
    dl_sv_top top{};
};

struct dl_save_area
{
    Arena arena;
    dl_sv_area view{};
};

struct dl_save_meta_read
{
    Arena arena;
    dl_save_meta view{};
};

extern "C"
{

    dl_save *dl_save_open(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_save * {
            const auto bytes = Copied(data, len);
            const auto file = core::gff4::File::Parse(bytes);
            if (!file)
            {
                Fail("not a GFF4 file: a saved game");
                return nullptr;
            }
            auto save = sv::Read(*file);
            if (!save)
            {
                Fail("not a saved game (GFF4 type SAVE)");
                return nullptr;
            }
            if (!save->hero)
            {
                Fail("the save has no hero (SavegamePlayerCharChar)");
                return nullptr;
            }
            auto out = std::make_unique<dl_save>();
            out->save = std::move(*save);
            const auto &s = out->save;
            auto &a = out->arena;
            auto &t = out->top;
            t.campaign = CampaignView(a, s.campaign);
            t.hero = Creature(a, *s.hero);
            // The save's PartyList (16003) may be absent; GetPartyListStruct (0x00642F60) then answers no struct.
            t.has_party = s.party.has_value();
            t.party = PartyView(a, s.party ? *s.party : sv::Party{});
            t.seconds_played = s.timePlayedSeconds;
            t.map_zoom = s.mapZoom;
            t.map_legend = s.mapLegend;
            std::vector<dl_sv_add_in> addIns;
            for (const auto &item : s.addIns)
            {
                dl_sv_add_in one{};
                one.uid = a.Str(item.uid);
                for (size_t i = 0; i < item.names.size(); ++i)
                    one.names[i] = a.Str(item.names[i]);
                addIns.push_back(one);
            }
            a.Set(t.add_ins, t.add_in_count, std::move(addIns));
            t.build = s.version.buildNumber;
            t.save_version = s.version.saveVersion;
            t.cheat_used = s.version.cheatUsed;
            std::vector<std::wstring> tags;
            for (const auto &area : s.areas)
                tags.push_back(area.tag);
            a.Set(t.area_tags, t.area_tag_count, tags);
            t.world_day = s.state.worldDay;
            t.world_time = s.state.worldTimeMs;
            t.next_effect_id = s.state.effectStartingId;
            std::vector<dl_sv_id_pool> idPools;
            for (const auto &pool : s.idPools)
            {
                if (pool.group == 0 && idPools.empty())
                    t.last_object_id = pool.lastId;
                idPools.push_back({pool.group, pool.lastId});
            }
            a.Set(t.id_pools, t.id_pool_count, std::move(idPools));
            std::vector<dl_sv_event> events;
            for (const auto &e : s.state.eventQueue)
            {
                dl_sv_event one{};
                one.kind = a.Str(e.label);
                one.day = static_cast<int32_t>(e.day);
                one.time = static_cast<int32_t>(e.time);
                one.caller = e.caller;
                one.target = e.target;
                one.id = static_cast<int32_t>(e.id);
                one.script_name = "";
                if (e.script)
                {
                    one.has_script = 1;
                    one.script_type = e.script->type;
                    one.script_creator = e.script->creator;
                    one.script_target = e.script->target;
                    one.script_name = a.Str(e.script->scriptName);
                    one.script_data = Data(a, e.script->data);
                }
                events.push_back(one);
            }
            a.Set(t.events, t.event_count, std::move(events));
            return out.release();
        });
    }

    dl_save_meta_read *dl_save_meta_parse(const uint8_t *data, size_t len)
    {
        return Guard([&]() -> dl_save_meta_read * {
            const auto bytes = Copied(data, len);
            const auto meta = core::SaveMeta::Parse(bytes);
            if (!meta)
            {
                Fail("not a save's metadata");
                return nullptr;
            }
            auto out = std::make_unique<dl_save_meta_read>();
            auto &v = out->view;
            v.seconds_played = meta->secondsPlayed;
            v.level = meta->level;
            v.character_class = meta->characterClass;
            v.gender = meta->gender;
            v.race = meta->race;
            v.background = meta->background;
            v.area = out->arena.Str(meta->area);
            v.character = out->arena.Str(meta->character);
            v.name = out->arena.Str(meta->name);
            v.story = out->arena.Str(meta->story);
            v.modules = out->arena.Str(meta->modules);
            v.module_overrides = out->arena.Str(meta->moduleOverrides);
            return out.release();
        });
    }

    const dl_save_meta *dl_save_meta_view(const dl_save_meta_read *meta)
    {
        return &meta->view;
    }

    void dl_save_meta_free(dl_save_meta_read *meta)
    {
        delete meta;
    }

    void dl_save_free(dl_save *save)
    {
        delete save;
    }

    const dl_sv_top *dl_save_top(const dl_save *save)
    {
        return &save->top;
    }

    dl_save_area *dl_save_area_read(const dl_save *save, const char *tag)
    {
        return Guard([&]() -> dl_save_area * {
            const auto *area = save->save.FindArea(Wide(tag));
            if (!area)
                return nullptr;
            auto out = std::make_unique<dl_save_area>();
            out->view = AreaView(out->arena, *area);
            return out.release();
        });
    }

    const dl_sv_area *dl_save_area_view(const dl_save_area *area)
    {
        return &area->view;
    }

    void dl_save_area_free(dl_save_area *area)
    {
        delete area;
    }

} // extern "C"

// The writing of a saved game, in the same unit for the helpers above.
#include "save_write.inc"
