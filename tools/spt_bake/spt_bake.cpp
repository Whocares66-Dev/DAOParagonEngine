// spt_bake: a SpeedTree (.spt) baked into a mesh, once, on the player's machine (issue #31).
//
// The game's trees and grass are SpeedTree RT 4.1 files: parameters, not meshes. Their geometry
// is made only by the game's own speedtreert.dll, which is 32-bit, so this small x86 tool loads
// it from the player's install, makes each tree as the engine does and writes what it made to a
// cache outside the repository, which Paragon (64-bit) reads (crates/paragon/src/trees.rs).
// Nothing of the game's is in this file or the repository: the DLL is the player's, called here.
//
//     spt_bake <speedtreert.dll> <out_dir> <tree.spt>...
//     spt_bake --wind <speedtreert.dll> <out_file> <9 numbers>     (the wind table, below)
//
// writes <out_dir>/<tree>.ptree for each, and a line per tree on stdout ("ok <name>" or
// "failed <name>: <why>"); exits 1 if any failed.
//
// The calls are the engine's (DAOLib dev/TREES.md, read by lib-agent-2; checked here in the exe's
// decompilation, 2026-10-18): SpeedTreeLibrary's constructor (0x0053674C) sets the texture flip
// (SetTextureFlip(true): v is 1 - v, as Direct3D's textures run) before any tree; LoadTree
// (0x00531B80) sets the wind matrix count (SetNumWindMatrices(6), matching LoadWinds 0x005369C0)
// before loading the file from memory (0x00531C56); the level's model (0x00537400 -> 0x00533DA0)
// sets every lighting method to dynamic (0) and every wind method to the GPU's (0),
// SetTreeSize(-1, -1) (the file's own size; the DLL refuses sizes of 0 or less),
// Compute(NULL, seed 1, true), leaf rocking on and drop to billboard on, then GetGeometry once per
// kind (0x005339E0: 1 branches, 2 fronds, 4 leaves, 8 billboards). With the seed fixed, every
// instance of a tree shares this one geometry.
//
// SGeometry's layout has no public header; it was read by dumping what GetGeometry fills, with
// the exe's readers (0x005339E0, 0x0052C0A0) to confirm (scratch probe, 2026-10-18). In 32-bit
// words:
//   SGeometry: [0..23] branches (SIndexed), [24..47] fronds (SIndexed), [48] the number of leaf
//     levels of detail, [49] SLeaf* (one per level, 0x48 bytes each), [50..] the 360° billboard:
//     [50] width, [51] height, [52] its number of images, [53] their texture coordinates (8 floats
//     each, the .spt's token 10003: the corners right top, left top, left bottom, right bottom,
//     u v each, v negated by the flip), [62] the images' cross-fade (S360Billboard +0x30, DAOLib
//     dev/TREES.md 3); the rest (the horizontal billboard) not read.
//   SIndexed: [0] levels of detail, [1] int[lod] strips, [2] int*[lod] strip lengths,
//     [3] int**[lod] strips (indices), [4] vertices, [5] colours (static lighting only),
//     [6] normals, [7] binormals, [8] tangents, [9] coordinates (3 floats each), [10] [11] wind
//     weights (1 float each), [12] [13] wind matrix indices (1 byte each), [14] (-1 here; not
//     read), [15] the alpha test value, [16..23] texture coordinates per layer (2 floats each;
//     0 diffuse, 1 detail, 2 normal map, ... 7 self-shadow).
//   SLeaf (a vtable first): [1] its discrete level, [2] leaves, [3] [4] two floats not read,
//     [5] each leaf's map (1 byte), [6] each leaf's card (1 byte; the exe's 0x0052C0A0 indexes
//     the cards by it), [7] centres (3 floats), [8] colours (RGBA bytes), [9] dimming (1 float),
//     [10] normals, [11] binormals, [12] tangents (3 floats each), [13] [14] wind weights,
//     [15] [16] wind matrix indices, [17] SCard* (9 words each).
//   SCard: width, height, pivot (u, v), two angle offsets, float* texture coordinates (4 corners,
//     u v each), float* corners (4, x y z w each, about the centre, for the default camera: x
//     toward the eye, y right, z up), SMesh* (a leaf mesh where it has 3 indices or more; the
//     exe's test, 0x0052C0A0).
//   SMesh (DAOLib dev/TREES.md 2, the exe's 0x0052C8E0): [0] vertices, [1] coordinates, [2] texture
//     coordinates, [3] normals, [4] [5] binormals and tangents (not read), [6] indices, [7] int* indices.
//   SMapBank (GetMapBank): [0] the branch maps (char*[8], a layer each), [1] [2] the leaf maps'
//     count and char**[n], [3] [4] the fronds', [5] the composite map (char*[8]: the leaves' and
//     fronds' atlas, <level>_Diffuse.dds), [6] the billboards' (char*[8]).
//
// The file written (.ptree), little-endian, every field 4 bytes and every array padded to 4:
//   "PTRE", u32 version (8)
//   f32[6] the tree's box (min x y z, max x y z), in the tree's space (Z up, the file's units)
//   f32 the tree's size and its variance (GetTreeSize), which its levels of detail go by
//   6 strings (u32 length, the bytes, padding): the branches' diffuse and normal maps, the
//     composite's diffuse and normal maps, the billboards' diffuse and normal maps; "" for none
//   2 indexed sets, branches then fronds, each:
//     f32 alpha test value; u32 vertices n; f32 position[3n], normal[3n], binormal[3n],
//     tangent[3n], uv diffuse[2n], uv detail[2n], wind weight[2n]; u8 wind matrix[2n];
//     u32 levels; per level u32 index count, u32 indices (a triangle list preserving D3D9
//     PrimitiveTriangleStrip parity, 0x00536E80)
//   the leaves: u32 levels; per level u32 leaves n, f32 centre[3n], normal[12n] (four corners), binormal[3n],
//     tangent[3n] (corner 0), dimming[n], wind weight[2n]; u32 colour[n] (RGBA bytes); u8 map[n], card[n],
//     wind matrix[2n] (padded to 4); then that level's own SCard table (SLeaf[lod].m_pCards, 0x0052C5B0):
//     u32 card count; per card f32 width, height, pivot[2], angles[2], uv[8], u32 mesh vertices m
//     (0 for a card), and where m > 0 f32 position[3m], normal[3m], uv[2m], u32 index count, u32 indices
//   f32 SLeaf[0]'s rock and rustle scalars
//   the billboard: f32 width, height; u32 images k; f32 uv[8k]; f32 its images' cross-fade (token 75005); f32[2] the
//     lighting scalars of the billboards' vertices (spt_billboards0.vsh's v3.x, v3.y: GetLightShaderParams' floats 0 x 5
//     and 4 x 0, the model's +0x19C x +0x1B4 and +0x1B0 x +0x19C, stored at 0x00530B16 and 0x00530B25)
//   the levels of detail: u32 samples s; for each L = (i + 1)/s, i < s, what GetLodValues gives at L
//     (SLodValues, 0x24 bytes: i32 branch level, f32 its alpha, i32 frond level, f32 its alpha, i32[2] two
//     leaf levels, f32[2] their alphas, f32 the billboard's fade), the alphas 84 (opaque) to 255
//   u32 the tree's collision objects (GetNumCollisionObjects): the level's model puts a tree with any into the forest
//     the roof fade hides (0x005CBDE0 at 0x005CC00B), and gives its model flag 0x40000000 (0x00533F0E);
//     then each one (GetCollisionObject, as SpeedTreeInstance::CreatePhysicsActor 0x005313E0 reads them): u32 type
//     (0 sphere, 1 capsule, 2 box), f32 position[3], f32 dimensions[3] (a sphere's radius, a capsule's radius and
//     height, a box's three), f32 angles[3] (degrees; the engine's yaw, pitch and roll arguments, in this order)
//
// The levels of detail are the DLL's own: the engine asks GetLodValues each frame for each instance whose
// level is above 0 (0x0052CD60, DAOLib dev/TREES.md 3), and the 64-bit Paragon cannot call it, so it is
// asked here over the range, once.
#include <windows.h>

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace
{
using Construct = void(__thiscall *)(void *);
using LoadFromMemory = bool(__thiscall *)(void *, const unsigned char *, unsigned int);
using SetTreeSize = void(__thiscall *)(void *, float, float);
using Compute = bool(__thiscall *)(void *, const float *, unsigned int, bool);
using GetGeometry = void(__thiscall *)(void *, void *, unsigned int);
using SetMethod = void(__thiscall *)(void *, int);
using SetFlag = void(__thiscall *)(void *, bool);
using GetBox = void(__thiscall *)(const void *, float *);
using GetSize = void(__thiscall *)(const void *, float &, float &);
using GetBank = void(__thiscall *)(const void *, void *);
using SetStatic = void(__cdecl *)(bool);
using SetStaticInt = void(__cdecl *)(int);
using CurrentError = const char *(__cdecl *)();
using GetLodValues = void(__thiscall *)(void *, void *, float);
using Count = int(__thiscall *)(void *);
using GetCollisionObject = void(__thiscall *)(void *, unsigned int, int &, float *, float *, float *);
using GetLightParams = void(__thiscall *)(const void *, void *);

// The DLL's functions the engine calls, by their mangled names.
struct SpeedTree
{
    Construct construct = nullptr;
    Construct constructGeometry = nullptr;
    Construct constructBank = nullptr;
    LoadFromMemory load = nullptr;
    SetTreeSize setSize = nullptr;
    Compute compute = nullptr;
    GetGeometry geometry = nullptr;
    SetMethod lighting[3] = {};
    SetMethod wind[3] = {};
    SetFlag leafRocking = nullptr;
    SetStatic dropToBillboard = nullptr;
    SetStatic textureFlip = nullptr;
    SetStaticInt setNumWindMatrices = nullptr;
    GetBox box = nullptr;
    GetSize size = nullptr;
    GetBank bank = nullptr;
    CurrentError error = nullptr;
    Construct constructLodValues = nullptr;
    GetLodValues lodValues = nullptr;
    Count collisionObjects = nullptr;
    GetCollisionObject collisionObject = nullptr;
    Construct constructLightParams = nullptr;
    GetLightParams lightParams = nullptr;

    bool Bind(HMODULE dll, std::string &missing)
    {
        auto get = [&](auto &out, const char *name) {
            out = reinterpret_cast<std::remove_reference_t<decltype(out)>>(
                reinterpret_cast<void *>(GetProcAddress(dll, name)));
            if (!out)
                missing = name;
        };
        get(construct, "??0CSpeedTreeRT@@QAE@XZ");
        get(constructGeometry, "??0SGeometry@CSpeedTreeRT@@QAE@XZ");
        get(constructBank, "??0SMapBank@CSpeedTreeRT@@QAE@XZ");
        get(load, "?LoadTree@CSpeedTreeRT@@QAE_NPBEI@Z");
        get(setSize, "?SetTreeSize@CSpeedTreeRT@@QAEXMM@Z");
        get(compute, "?Compute@CSpeedTreeRT@@QAE_NPBMI_N@Z");
        get(geometry, "?GetGeometry@CSpeedTreeRT@@QAEXAAUSGeometry@1@I@Z");
        get(lighting[0], "?SetBranchLightingMethod@CSpeedTreeRT@@QAEXW4ELightingMethod@1@@Z");
        get(lighting[1], "?SetLeafLightingMethod@CSpeedTreeRT@@QAEXW4ELightingMethod@1@@Z");
        get(lighting[2], "?SetFrondLightingMethod@CSpeedTreeRT@@QAEXW4ELightingMethod@1@@Z");
        get(wind[0], "?SetBranchWindMethod@CSpeedTreeRT@@QAEXW4EWindMethod@1@@Z");
        get(wind[1], "?SetLeafWindMethod@CSpeedTreeRT@@QAEXW4EWindMethod@1@@Z");
        get(wind[2], "?SetFrondWindMethod@CSpeedTreeRT@@QAEXW4EWindMethod@1@@Z");
        get(leafRocking, "?SetLeafRockingState@CSpeedTreeRT@@QAEX_N@Z");
        get(dropToBillboard, "?SetDropToBillboard@CSpeedTreeRT@@SAX_N@Z");
        get(textureFlip, "?SetTextureFlip@CSpeedTreeRT@@SAX_N@Z");
        get(setNumWindMatrices, "?SetNumWindMatrices@CSpeedTreeRT@@SAXH@Z");
        get(box, "?GetBoundingBox@CSpeedTreeRT@@QBEXPAM@Z");
        get(size, "?GetTreeSize@CSpeedTreeRT@@QBEXAAM0@Z");
        get(bank, "?GetMapBank@CSpeedTreeRT@@QBEXAAUSMapBank@1@@Z");
        get(error, "?GetCurrentError@CSpeedTreeRT@@SAPBDXZ");
        get(constructLodValues, "??0SLodValues@CSpeedTreeRT@@QAE@XZ");
        get(lodValues, "?GetLodValues@CSpeedTreeRT@@QAEXAAUSLodValues@1@M@Z");
        get(collisionObjects, "?GetNumCollisionObjects@CSpeedTreeRT@@QAEHXZ");
        get(collisionObject, "?GetCollisionObject@CSpeedTreeRT@@QAEXIAAW4ECollisionObjectType@1@PAM11@Z");
        get(constructLightParams, "??0SLightShaderParams@CSpeedTreeRT@@QAE@XZ");
        get(lightParams, "?GetLightShaderParams@CSpeedTreeRT@@QBEXAAUSLightShaderParams@1@@Z");
        return missing.empty();
    }
};

// Room for the DLL's objects, whose sizes are not published: the engine's tree class derives
// from CSpeedTreeRT with its own fields from +0x1C0, and keeps an SGeometry in 0x198 bytes
// (0x005339E0's slots are 0x1C0 apart, 0x28 of the engine's before each).
constexpr size_t kTreeRoom = 0x2000;
constexpr size_t kGeometryRoom = 0x1000;

using Words = const uint32_t *;

template <typename T> const T *At(Words w, int i)
{
    return reinterpret_cast<const T *>(static_cast<uintptr_t>(w[i]));
}

float FloatAt(Words w, int i)
{
    float f;
    std::memcpy(&f, &w[i], 4);
    return f;
}

class Out
{
  public:
    std::vector<uint8_t> bytes;

    void U32(uint32_t v)
    {
        Raw(&v, 4);
    }
    void F32(float v)
    {
        Raw(&v, 4);
    }
    void Raw(const void *p, size_t n)
    {
        const auto *b = static_cast<const uint8_t *>(p);
        bytes.insert(bytes.end(), b, b + n);
    }
    void Pad()
    {
        while (bytes.size() % 4)
            bytes.push_back(0);
    }
    // n values of `per` floats, or zeros where the DLL gave none.
    void Floats(const float *p, size_t n, size_t per)
    {
        if (p)
            Raw(p, n * per * 4);
        else
            bytes.insert(bytes.end(), n * per * 4, 0);
    }
    void Bytes(const uint8_t *p, size_t n)
    {
        if (p)
            Raw(p, n);
        else
            bytes.insert(bytes.end(), n, 0);
    }
    void String(const char *s)
    {
        size_t n = s ? std::strlen(s) : 0;
        U32(static_cast<uint32_t>(n));
        Raw(s, n);
        Pad();
    }
};

// Two arrays of one value per vertex (the wind's two weights, or matrices) as pairs.
template <typename T> std::vector<T> Interleave(const T *a, const T *b, size_t n)
{
    std::vector<T> out(n * 2);
    for (size_t i = 0; i < n; ++i)
    {
        out[i * 2] = a ? a[i] : T{};
        out[i * 2 + 1] = b ? b[i] : T{};
    }
    return out;
}

// A level's strips as a triangle list, preserving D3D9 PrimitiveTriangleStrip parity (0x00536E80).
std::vector<uint32_t> Triangles(Words set, int lod, uint32_t vertices)
{
    std::vector<uint32_t> out;
    const int *strips = At<int>(set, 1);
    const int *const *lengths = At<const int *>(set, 2);
    const int *const *const *indices = At<const int *const *>(set, 3);
    if (!strips || !lengths || !indices)
        return out;
    for (int s = 0; s < strips[lod]; ++s)
    {
        const int *strip = indices[lod][s];
        for (int i = 0; i + 2 < lengths[lod][s]; ++i)
        {
            uint32_t a = strip[i], b = strip[i + 1], c = strip[i + 2];
            if (a == b || b == c || a == c || a >= vertices || b >= vertices || c >= vertices)
                continue;
            if (i % 2)
                std::swap(a, b);
            out.insert(out.end(), {a, b, c});
        }
    }
    return out;
}

void WriteIndexed(Out &out, Words set)
{
    uint32_t n = set[4];
    const float *xyz = At<float>(set, 9);
    const float *normals = At<float>(set, 6);
    if (!xyz)
        n = 0;
    out.F32(FloatAt(set, 15));
    out.U32(n);
    out.Floats(xyz, n, 3);
    out.Floats(normals, n, 3);
    out.Floats(At<float>(set, 7), n, 3);
    out.Floats(At<float>(set, 8), n, 3);
    out.Floats(At<float>(set, 16), n, 2);
    out.Floats(At<float>(set, 17), n, 2);
    auto weights = Interleave(At<float>(set, 10), At<float>(set, 11), n);
    out.Floats(weights.data(), n, 2);
    auto matrices = Interleave(At<uint8_t>(set, 12), At<uint8_t>(set, 13), n);
    out.Bytes(matrices.data(), n * 2);
    out.Pad();
    uint32_t lods = n ? set[0] : 0;
    out.U32(lods);
    for (uint32_t lod = 0; lod < lods; ++lod)
    {
        auto triangles = Triangles(set, static_cast<int>(lod), n);
        out.U32(static_cast<uint32_t>(triangles.size()));
        out.Raw(triangles.data(), triangles.size() * 4);
    }
}

// The cards of the tree last written that are leaf meshes (reported with its "ok" line).
int g_meshCards = 0;

void WriteLeaves(Out &out, Words geometry)
{
    uint32_t lods = geometry[48];
    const uint8_t *leaves = At<uint8_t>(geometry, 49);
    if (!leaves)
        lods = 0;
    out.U32(lods);
    bool countedMesh = false;
    for (uint32_t lod = 0; lod < lods; ++lod)
    {
        auto leaf = reinterpret_cast<Words>(leaves + lod * 0x48);
        uint32_t n = leaf[2];
        out.U32(n);
        out.Floats(At<float>(leaf, 7), n, 3);
        // The normals are four corners a leaf (the exe's NORMAL = normals[leaf * 4 + corner], 0x0052C5B0); the
        // binormal and tangent are read at corner 0 (the mesh leaves' frame, 0x0052C8E0).
        out.Floats(At<float>(leaf, 10), n * 4, 3);
        for (int w : {11, 12})
        {
            const float *p = At<float>(leaf, w);
            for (uint32_t i = 0; i < n; ++i)
                out.Floats(p ? p + i * 12 : nullptr, 1, 3);
        }
        out.Floats(At<float>(leaf, 9), n, 1);
        auto weights = Interleave(At<float>(leaf, 13), At<float>(leaf, 14), n);
        out.Floats(weights.data(), n, 2);
        out.Floats(reinterpret_cast<const float *>(At<uint32_t>(leaf, 8)), n, 1);
        out.Bytes(At<uint8_t>(leaf, 5), n);
        const uint8_t *card = At<uint8_t>(leaf, 6);
        out.Bytes(card, n);
        auto matrices = Interleave(At<uint8_t>(leaf, 15), At<uint8_t>(leaf, 16), n);
        out.Bytes(matrices.data(), n * 2);
        out.Pad();

        // Each leaf LOD owns its own SCard table (SLeaf[lod].m_pCards, 0x0052C5B0), carrying per-LOD scaling.
        int lodCards = 0;
        for (uint32_t i = 0; card && i < n; ++i)
            lodCards = card[i] + 1 > lodCards ? card[i] + 1 : lodCards;
        Words cardTable = n ? At<uint32_t>(leaf, 17) : nullptr;
        if (!cardTable)
            lodCards = 0;
        out.U32(static_cast<uint32_t>(lodCards));
        for (int c = 0; c < lodCards; ++c)
        {
            Words scard = cardTable + c * 9;
            for (int k = 0; k < 6; ++k)
                out.F32(FloatAt(scard, k));
            out.Floats(At<float>(scard, 6), 4, 2);
            // SCard::m_pCoords (word 7) is omitted: the runtime builds the planar card rectangle directly
            // from (width, height, pivot) matching spt_leafcards.vsh (0x0052C5B0).
            Words mesh = At<uint32_t>(scard, 8);
            bool isMesh = mesh && static_cast<int>(mesh[6]) >= 3 && mesh[0] > 0;
            uint32_t m = isMesh ? mesh[0] : 0;
            out.U32(m);
            if (!countedMesh && m)
                ++g_meshCards;
            if (m)
            {
                out.Floats(At<float>(mesh, 1), m, 3);
                out.Floats(At<float>(mesh, 3), m, 3);
                out.Floats(At<float>(mesh, 2), m, 2);
                out.U32(mesh[6]);
                out.Raw(At<int>(mesh, 7), mesh[6] * 4);
            }
        }
        if (lodCards > 0)
            countedMesh = true;
    }
    // SLeaf[0]'s rock and rustle scalars (tokens 21000, 21001), which the exe binds as g_vLeafAngleScalars (0x00531316).
    out.F32(lods ? FloatAt(reinterpret_cast<Words>(leaves), 3) : 0.0F);
    out.F32(lods ? FloatAt(reinterpret_cast<Words>(leaves), 4) : 0.0F);
}

void WriteBillboard(Out &out, Words geometry)
{
    uint32_t images = geometry[52];
    const float *uv = At<float>(geometry, 53);
    if (!uv || images > 256)
        images = 0;
    out.F32(images ? FloatAt(geometry, 50) : 0.0F);
    out.F32(images ? FloatAt(geometry, 51) : 0.0F);
    out.U32(images);
    out.Floats(uv, images, 8);
    // S360Billboard +0x30: the tree's token 75005, the images' own cross-fade ("billboard transition / 2").
    out.F32(images ? FloatAt(geometry, 62) : 0.0F);
}

// The samples of the level of detail written: L from 1/kLodSamples to 1. The exe asks only above 0
// (0x0052CD60 shows the billboard alone at 0 or below).
constexpr uint32_t kLodSamples = 1024;

void WriteLods(const SpeedTree &st, void *tree, Out &out)
{
    out.U32(kLodSamples);
    for (uint32_t i = 0; i < kLodSamples; ++i)
    {
        uint32_t values[9] = {};
        st.constructLodValues(values);
        st.lodValues(tree, values, static_cast<float>(i + 1) / static_cast<float>(kLodSamples));
        out.Raw(values, sizeof values);
    }
}

// One map's name from the bank's char*[8] at word i, layer `layer`; "" where none.
const char *MapName(Words bank, int i, int layer)
{
    const char *const *maps = At<const char *>(bank, i);
    return maps && maps[layer] ? maps[layer] : "";
}

struct Baked
{
    std::vector<uint8_t> bytes;
    std::string error;
};

// The tree made and written, as the engine makes it. Plain C++ objects only outside the SEH
// guard below.
bool BakeInto(const SpeedTree &st, const std::vector<uint8_t> &spt, Out &out, std::string &error)
{
    void *tree = std::calloc(1, kTreeRoom);
    st.construct(tree);
    if (!st.load(tree, spt.data(), static_cast<unsigned>(spt.size())))
    {
        error = std::string("LoadTree: ") + st.error();
        return false;
    }
    for (int i = 0; i < 3; ++i)
    {
        st.lighting[i](tree, 0);
        st.wind[i](tree, 0);
    }
    st.setSize(tree, -1.0F, -1.0F);
    if (!st.compute(tree, nullptr, 1, true))
    {
        error = std::string("Compute: ") + st.error();
        return false;
    }
    st.leafRocking(tree, true);
    st.dropToBillboard(true);

    out.Raw("PTRE", 4);
    out.U32(8);
    float box[6] = {};
    st.box(tree, box);
    out.Raw(box, sizeof box);
    float size = 0, variance = 0;
    st.size(tree, size, variance);
    out.F32(size);
    out.F32(variance);

    void *bank = std::calloc(1, kGeometryRoom);
    st.constructBank(bank);
    st.bank(tree, bank);
    auto b = static_cast<Words>(bank);
    out.String(MapName(b, 0, 0));
    out.String(MapName(b, 0, 2));
    out.String(MapName(b, 5, 0));
    out.String(MapName(b, 5, 2));
    out.String(MapName(b, 6, 0));
    out.String(MapName(b, 6, 2));

    // A fresh SGeometry for each kind, as the engine keeps one per kind.
    auto geometry = [&](unsigned kind) {
        void *g = std::calloc(1, kGeometryRoom);
        st.constructGeometry(g);
        st.geometry(tree, g, kind);
        return static_cast<Words>(g);
    };
    WriteIndexed(out, geometry(1));
    WriteIndexed(out, geometry(2) + 24);
    WriteLeaves(out, geometry(4));
    WriteBillboard(out, geometry(8));
    // The model's lighting scalars (the engine keeps the SLightShaderParams at +0x19C, 7 floats to +0x1B8); the
    // billboards' vertices carry f0 x f5 and f4 x f0.
    {
        float params[32] = {};
        st.constructLightParams(params);
        st.lightParams(tree, params);
        out.F32(params[0] * params[5]);
        out.F32(params[4] * params[0]);
    }
    // After the geometry, as the engine asks it per frame of a tree already made.
    WriteLods(st, tree, out);
    {
        const int objects = st.collisionObjects(tree);
        out.U32(static_cast<uint32_t>(objects));
        for (int i = 0; i < objects; ++i)
        {
            int type = 0;
            float position[3] = {}, dimensions[3] = {}, angles[3] = {};
            st.collisionObject(tree, static_cast<unsigned int>(i), type, position, dimensions, angles);
            out.U32(static_cast<uint32_t>(type));
            out.F32(position[0]), out.F32(position[1]), out.F32(position[2]);
            out.F32(dimensions[0]), out.F32(dimensions[1]), out.F32(dimensions[2]);
            out.F32(angles[0]), out.F32(angles[1]), out.F32(angles[2]);
        }
    }
    // The DLL's objects are left for the process's end: their destructors are not needed.
    return true;
}

bool Guarded(const SpeedTree &st, const std::vector<uint8_t> &spt, Out &out, std::string &error, bool &crashed)
{
#ifdef _MSC_VER
    __try
    {
        return BakeInto(st, spt, out, error);
    }
    __except (EXCEPTION_EXECUTE_HANDLER)
    {
        crashed = true;
        return false;
    }
#else
    (void)crashed;
    return BakeInto(st, spt, out, error);
#endif
}

bool ReadFile(const std::wstring &path, std::vector<uint8_t> &out)
{
    FILE *f = nullptr;
    if (_wfopen_s(&f, path.c_str(), L"rb") != 0 || !f)
        return false;
    std::fseek(f, 0, SEEK_END);
    long n = std::ftell(f);
    std::fseek(f, 0, SEEK_SET);
    out.resize(n > 0 ? static_cast<size_t>(n) : 0);
    bool ok = std::fread(out.data(), 1, out.size(), f) == out.size();
    std::fclose(f);
    return ok;
}

// Written to a temporary file first, then moved over: a reader never sees half a file.
bool WriteFile(const std::wstring &path, const std::vector<uint8_t> &bytes)
{
    std::wstring partial = path + L".partial";
    FILE *f = nullptr;
    if (_wfopen_s(&f, partial.c_str(), L"wb") != 0 || !f)
        return false;
    bool ok = std::fwrite(bytes.data(), 1, bytes.size(), f) == bytes.size();
    ok = std::fclose(f) == 0 && ok;
    return ok && MoveFileExW(partial.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING);
}

std::wstring Stem(const std::wstring &path)
{
    size_t slash = path.find_last_of(L"\\/");
    std::wstring name = slash == std::wstring::npos ? path : path.substr(slash + 1);
    size_t dot = name.find_last_of(L'.');
    return dot == std::wstring::npos ? name : name.substr(0, dot);
}

std::string Narrow(const std::wstring &s)
{
    int n = WideCharToMultiByte(CP_UTF8, 0, s.c_str(), -1, nullptr, 0, nullptr, nullptr);
    std::string out(n > 0 ? n - 1 : 0, '\0');
    WideCharToMultiByte(CP_UTF8, 0, s.c_str(), -1, out.data(), n, nullptr, nullptr);
    return out;
}

// ---- The wind table (issue #382) ----
//
//     spt_bake --wind <speedtreert.dll> <out_file> <strength> <dx> <dy> <dz> <gust min> <gust max> <frequency> <min
//     duration> <max duration>
//
// (2026-11-05: the exe's own GraphicsStructures::CSpeedTreeWind, 0x00A56BC0, is another wind, the world's, ported in
// paragon-core's speedtree_wind; it does not give the DLL's leaf angles or start, checked against this table, so the
// trees keep this bake.)
// The trees' wind is five CSpeedWinds of the DLL, each loaded with a text the exe builds (SpeedTreeLibrary::LoadWinds
// 0x005369C0) and given the area's strength, direction and gusts, then advanced each frame to the game's time plus
// k * 0.2 (0x0052ED90); the matrices and the leaves' rock and rustle angles it gives are what the shaders read. The
// DLL cannot be called from the 64-bit game, so the table is asked of it once, over a minute at 30 Hz, the last
// seconds blended to the first so that it loops (the gusts are random in the game; here they are one draw).
//
// The file, little-endian: "PWND", u32 version (1), u32 winds (5), u32 samples (the loop's), u32 texels (28), then for
// each wind, each sample, each texel a float4: texels 0..23 the six wind matrices' rows (GetWindMatrix, four rows of
// four, as the shader's g_amWindMatrices), texels 24..27 the eight leaf angles' (rock, rustle) in radians, two to a
// texel.
using WindLoad = bool(__thiscall *)(void *, char *, unsigned int);
using WindDirection = void(__thiscall *)(void *, float, float, float, float);
using WindGusting = void(__thiscall *)(void *, float, float, float, float, float);
using WindAdvance = void(__thiscall *)(void *, float, bool, bool, float, float, float);
using WindMatrix = const float *(__thiscall *)(const void *, unsigned int);
using WindAngles = bool(__thiscall *)(const void *, float *);

constexpr int kWinds = 5;
constexpr int kWindMatrices = 6;
constexpr int kWindSamples = 1800; // the loop: 60 s at 30 Hz
constexpr int kWindBlend = 60;     // the seconds blended: the raw samples run this far past the loop
constexpr int kWindTexels = 28;

struct Quat
{
    float x, y, z, w;
};

Quat NormalizeQuat(Quat q)
{
    const float len = std::sqrt(q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w);
    if (len > 0.0F)
    {
        const float inv = 1.0F / len;
        return {q.x * inv, q.y * inv, q.z * inv, q.w * inv};
    }
    return {0.0F, 0.0F, 0.0F, 1.0F};
}

// Extracts the unit quaternion of a 4x4 matrix's upper-left 3x3 rotation block (Shepperd's method).
Quat MatToQuat(const float *m)
{
    const float m00 = m[0], m01 = m[1], m02 = m[2];
    const float m10 = m[4], m11 = m[5], m12 = m[6];
    const float m20 = m[8], m21 = m[9], m22 = m[10];
    const float trace = m00 + m11 + m22;
    Quat q;
    if (trace > 0.0F)
    {
        const float s = 2.0F * std::sqrt(trace + 1.0F);
        const float inv = 1.0F / s;
        q = {(m21 - m12) * inv, (m02 - m20) * inv, (m10 - m01) * inv, 0.25F * s};
    }
    else if (m00 > m11 && m00 > m22)
    {
        const float s = 2.0F * std::sqrt(1.0F + m00 - m11 - m22);
        const float inv = 1.0F / s;
        q = {0.25F * s, (m01 + m10) * inv, (m02 + m20) * inv, (m21 - m12) * inv};
    }
    else if (m11 > m22)
    {
        const float s = 2.0F * std::sqrt(1.0F + m11 - m00 - m22);
        const float inv = 1.0F / s;
        q = {(m01 + m10) * inv, 0.25F * s, (m12 + m21) * inv, (m02 - m20) * inv};
    }
    else
    {
        const float s = 2.0F * std::sqrt(1.0F + m22 - m00 - m11);
        const float inv = 1.0F / s;
        q = {(m02 + m20) * inv, (m12 + m21) * inv, 0.25F * s, (m10 - m01) * inv};
    }
    return NormalizeQuat(q);
}

// Shortest-arc spherical linear interpolation between two unit quaternions.
Quat SlerpQuat(Quat b, Quat a, float t)
{
    float dot = b.x * a.x + b.y * a.y + b.z * a.z + b.w * a.w;
    if (dot < 0.0F)
    {
        a = {-a.x, -a.y, -a.z, -a.w};
        dot = -dot;
    }
    if (dot > 0.9995F)
    {
        return NormalizeQuat({
            b.x + (a.x - b.x) * t,
            b.y + (a.y - b.y) * t,
            b.z + (a.z - b.z) * t,
            b.w + (a.w - b.w) * t,
        });
    }
    const float theta = std::acos((std::min)(dot, 1.0F));
    const float invSin = 1.0F / std::sin(theta);
    const float wb = std::sin((1.0F - t) * theta) * invSin;
    const float wa = std::sin(t * theta) * invSin;
    return NormalizeQuat({
        b.x * wb + a.x * wa,
        b.y * wb + a.y * wa,
        b.z * wb + a.z * wa,
        b.w * wb + a.w * wa,
    });
}

// Blends two 4x4 wind rotation matrices via quaternion SLERP so the 3x3 stays orthonormal (det == 1).
void BlendWindMatrix(const float *b, const float *a, float t, float out[16])
{
    const Quat q = SlerpQuat(MatToQuat(b), MatToQuat(a), t);
    const float xx = q.x * q.x, yy = q.y * q.y, zz = q.z * q.z;
    const float xy = q.x * q.y, xz = q.x * q.z, yz = q.y * q.z;
    const float wx = q.w * q.x, wy = q.w * q.y, wz = q.w * q.z;
    out[0] = 1.0F - 2.0F * (yy + zz);
    out[1] = 2.0F * (xy - wz);
    out[2] = 2.0F * (xz + wy);
    out[3] = b[3] + (a[3] - b[3]) * t;
    out[4] = 2.0F * (xy + wz);
    out[5] = 1.0F - 2.0F * (xx + zz);
    out[6] = 2.0F * (yz - wx);
    out[7] = b[7] + (a[7] - b[7]) * t;
    out[8] = 2.0F * (xz - wy);
    out[9] = 2.0F * (yz + wx);
    out[10] = 1.0F - 2.0F * (xx + yy);
    out[11] = b[11] + (a[11] - b[11]) * t;
    out[12] = b[12] + (a[12] - b[12]) * t;
    out[13] = b[13] + (a[13] - b[13]) * t;
    out[14] = b[14] + (a[14] - b[14]) * t;
    out[15] = b[15] + (a[15] - b[15]) * t;
}

bool BakeWind(HMODULE dll, const std::wstring &path, const float v[9])
{
    auto get = [&](const char *name) { return reinterpret_cast<void *>(GetProcAddress(dll, name)); };
    auto construct = reinterpret_cast<Construct>(get("??0CSpeedWind@@QAE@XZ"));
    auto load = reinterpret_cast<WindLoad>(get("?Load@CSpeedWind@@QAE_NPADI@Z"));
    auto direction = reinterpret_cast<WindDirection>(get("?SetWindStrengthAndDirection@CSpeedWind@@QAEXMMMM@Z"));
    auto gusting = reinterpret_cast<WindGusting>(get("?SetGusting@CSpeedWind@@QAEXMMMMM@Z"));
    auto advance = reinterpret_cast<WindAdvance>(get("?Advance@CSpeedWind@@QAEXM_N0MMM@Z"));
    auto matrix = reinterpret_cast<WindMatrix>(get("?GetWindMatrix@CSpeedWind@@QBEPAMI@Z"));
    auto rock = reinterpret_cast<WindAngles>(get("?GetRockAngles@CSpeedWind@@QBE_NPAM@Z"));
    auto rustle = reinterpret_cast<WindAngles>(get("?GetRustleAngles@CSpeedWind@@QBE_NPAM@Z"));
    if (!construct || !load || !direction || !gusting || !advance || !matrix || !rock || !rustle)
        return false;
    // The exe's text (0x005369C0), line for line.
    char text[] = "NumWindMatricesAndLeafAngles 6 8 \n"
                  "WindResponseAndLimit 0.4 0.01\n"
                  "MaxBendAngle 35\n"
                  "BranchExponent 2\n"
                  "LeafExponent 2\n"
                  "GustStrengthMinMax 0.25 1\n"
                  "GustDurationMinMax 2 5\n"
                  "GustFrequency 0.00166667\n"
                  "BranchOscillationX_LaLsHaHs 0.3 3 6 3\n"
                  "BranchOscillationY_LaLsHaHs 0.1 4 8 4\n"
                  "LeafRocking_LaLsHaHs 1 2 2 10\n"
                  "LeafRustling_LaLsHaHs 3 1 2 20\n";
    const float strength = v[0], dx = v[1], dy = v[2], dz = v[3], gustMin = v[4], gustMax = v[5], frequency = v[6],
                durMin = v[7], durMax = v[8];
    const int samples = kWindSamples + kWindBlend;
    // raw[wind][sample][texel][4]
    std::vector<float> raw(static_cast<size_t>(kWinds) * samples * kWindTexels * 4, 0.0F);
    for (int k = 0; k < kWinds; ++k)
    {
        auto *wind = static_cast<char *>(std::calloc(1, 64));
        construct(wind);
        if (!load(wind, text, static_cast<unsigned>(std::strlen(text))))
            return false;
        direction(wind, strength, dx, dy, dz);
        gusting(wind, gustMin, gustMax > gustMin ? gustMax : gustMin, frequency, durMin, durMax > durMin ? durMax : durMin);
        for (int i = 0; i < samples; ++i)
        {
            advance(wind, static_cast<float>(k) * 0.2F + static_cast<float>(i) / 30.0F, true, false, 0.0F, 0.0F, 0.0F);
            float *at = &raw[(static_cast<size_t>(k) * samples + i) * kWindTexels * 4];
            for (unsigned m = 0; m < 6; ++m)
            {
                const float *mat = matrix(wind, m);
                if (mat)
                    std::memcpy(at + m * 16, mat, 16 * sizeof(float));
            }
            float rocks[20] = {}, rustles[20] = {};
            rock(wind, rocks);
            rustle(wind, rustles);
            for (int a = 0; a < 8; ++a)
            {
                at[24 * 4 + a * 2] = rocks[a] * 0.0174533F;
                at[24 * 4 + a * 2 + 1] = rustles[a] * 0.0174533F;
            }
        }
    }
    Out out;
    out.Raw("PWND", 4);
    out.U32(1);
    out.U32(kWinds);
    out.U32(kWindSamples);
    out.U32(kWindTexels);
    const size_t per = static_cast<size_t>(kWindTexels) * 4;
    for (int k = 0; k < kWinds; ++k)
        for (int i = 0; i < kWindSamples; ++i)
        {
            const float *a = &raw[(static_cast<size_t>(k) * samples + i) * per];
            const float *b = &raw[(static_cast<size_t>(k) * samples + i + kWindSamples) * per];
            // The first seconds run toward what the raw samples do past the loop's end, so the end meets the start.
            // Blend the six 4x4 rotation matrices via quaternion SLERP (preserving det == 1) and the scalar leaf
            // angles (texels 24..27) linearly.
            if (i < kWindBlend)
            {
                const float t = static_cast<float>(i) / static_cast<float>(kWindBlend);
                for (int m = 0; m < kWindMatrices; ++m)
                {
                    float blended[16];
                    BlendWindMatrix(b + m * 16, a + m * 16, t, blended);
                    out.Raw(blended, sizeof blended);
                }
                for (size_t j = static_cast<size_t>(kWindMatrices) * 16; j < per; ++j)
                    out.F32(b[j] + (a[j] - b[j]) * t);
            }
            else
            {
                out.Raw(a, per * sizeof(float));
            }
        }
    return WriteFile(path, out.bytes);
}
} // namespace

int wmain(int argc, wchar_t **argv)
{
    if (argc == 13 && std::wstring(argv[1]) == L"--wind")
    {
        HMODULE dll = LoadLibraryW(argv[2]);
        float v[9];
        for (int i = 0; i < 9; ++i)
            v[i] = static_cast<float>(std::wcstod(argv[4 + i], nullptr));
        if (!dll || !BakeWind(dll, argv[3], v))
        {
            std::printf("failed wind\n");
            return 1;
        }
        std::printf("ok wind\n");
        return 0;
    }
    if (argc < 4)
    {
        std::fprintf(stderr, "usage: spt_bake <speedtreert.dll> <out_dir> <tree.spt>...\n");
        return 2;
    }
    // The DLL asks for Microsoft.VC80.CRT by its embedded manifest, which the loader honours.
    HMODULE dll = LoadLibraryW(argv[1]);
    if (!dll)
    {
        std::fprintf(stderr, "cannot load %s (error %lu)\n", Narrow(argv[1]).c_str(), GetLastError());
        return 2;
    }
    SpeedTree st;
    std::string missing;
    if (!st.Bind(dll, missing))
    {
        std::fprintf(stderr, "%s lacks %s\n", Narrow(argv[1]).c_str(), missing.c_str());
        return 2;
    }
    st.textureFlip(true);
    // SpeedTreeModel::LoadTree (0x00531B80) calls SetNumWindMatrices(speedWind->GetNumWindMatrices()) = 6 before
    // LoadTree so branch, frond, and leaf vertices sample all 6 wind matrices (0..5) instead of the DLL's default 4.
    st.setNumWindMatrices(kWindMatrices);
    std::wstring outDir = argv[2];
    int failed = 0;
    for (int i = 3; i < argc; ++i)
    {
        std::wstring stem = Stem(argv[i]);
        std::vector<uint8_t> spt;
        std::string error;
        Out out;
        bool crashed = false;
        g_meshCards = 0;
        if (!ReadFile(argv[i], spt))
            error = "cannot read it";
        else if (!Guarded(st, spt, out, error, crashed))
            error = crashed ? "the DLL faulted" : error;
        else if (!WriteFile(outDir + L"\\" + stem + L".ptree", out.bytes))
            error = "cannot write its mesh";
        if (error.empty())
            std::printf(g_meshCards ? "ok %s (%d leaf mesh cards)\n" : "ok %s\n", Narrow(stem).c_str(), g_meshCards);
        else
        {
            std::printf("failed %s: %s\n", Narrow(stem).c_str(), error.c_str());
            ++failed;
        }
        std::fflush(stdout);
    }
    return failed ? 1 : 0;
}
