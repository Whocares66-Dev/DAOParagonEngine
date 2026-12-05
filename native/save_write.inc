// A saved game written (core's savegame::Write, DAOLib #221): the original's bytes with Paragon's state laid over
// what core read of them. Included at the end of daolib_shim.cpp, which holds the helpers it uses.
//
// The model is Paragon's (the views of daolib_shim.h, which daolib-sys fills from its Saved* structs: capture.rs's
// work); this is its mapping to core's Save, in one place. Core's Save is read from the original, each object the
// views name is found in it by its id (in any list: an object that moved is a copy of the one it was) and has the
// fields Paragon carries laid over it, so what Paragon does not model rides along as the file had it. A field that
// capture.rs fixes at a stand-in (a creature's importance, its class ranks, an item's cost, ...) is not laid over an
// object the file has; an object the file lacks gets every one.

#include <algorithm>
#include <cwctype>
#include <unordered_map>
#include <unordered_set>

namespace
{

template <class V> std::span<const V> Span(const V *at, uint32_t count)
{
    return at && count ? std::span<const V>(at, count) : std::span<const V>();
}

template <class T, class V> void Assign(std::vector<T> &to, const V *at, uint32_t count)
{
    to.clear();
    for (const auto &v : Span(at, count))
        to.push_back(static_cast<T>(v));
}

sv::Vec3 V3(const float (&f)[3])
{
    return {f[0], f[1], f[2]};
}

sv::Quat Q4(const float (&f)[4])
{
    return {f[0], f[1], f[2], f[3]};
}

// An orientation is set where it turns: Paragon keeps a facing and builds the quaternion from it, so one that is the
// same turn within a hundredth of a degree is left as the file has it.
void PutTurn(sv::Opt<sv::Quat> &field, const float (&f)[4], bool make)
{
    if (!field)
    {
        if (make)
            field = Q4(f);
        return;
    }
    const auto &q = *field;
    const float dot = std::abs(q.x * f[0] + q.y * f[1] + q.z * f[2] + q.w * f[3]);
    if (dot < 0.9999999f)
        field = Q4(f);
}

bool SameText(std::wstring_view a, std::wstring_view b)
{
    return a.size() == b.size() && std::equal(a.begin(), a.end(), b.begin(), [](wchar_t x, wchar_t y) {
               return std::towlower(x) == std::towlower(y);
           });
}

// A field the file has, or any field of an object the file lacks, is set.
template <class T> void Put(sv::Opt<T> &field, T value, bool make)
{
    if (field || make)
        field = std::move(value);
}

// What the objects of the original are, by id, and the ids in use, for the objects Paragon made.
struct WriteCtx
{
    sv::Save before;
    std::unordered_map<uint32_t, const sv::Creature *> creatures;
    std::unordered_map<uint32_t, const sv::Placeable *> placeables;
    std::unordered_map<uint32_t, const sv::Trigger *> triggers;
    std::unordered_map<uint32_t, const sv::Waypoint *> waypoints;
    std::unordered_map<uint32_t, const sv::Item *> items;
    std::unordered_set<uint32_t> used;
    // The file's sound objects' and areas of effect's ids, each kept once by the write that gives it again (`Keep`).
    std::unordered_set<uint32_t> owned;
    uint32_t lastId = 0;
    // The highest id handed out by Claim: the pool's counter is raised to it and no further, since a file's own
    // counter can sit below the highest id in use (three of sixteen real saves) and an unchanged write keeps it.
    uint32_t claimedMax = 0;
    int32_t lastEffect = 0;
    uint32_t created = 0, removed = 0, renumbered = 0;
    // The original is core's blank: a new write, not a rewrite of a file.
    bool fresh = false;
    // The campaign's resource, the module the party is playing under.
    std::wstring module;
    std::vector<std::string> notes;

    void Use(const sv::Opt<uint32_t> &id)
    {
        if (id && *id != sv::kNoObject)
            used.insert(*id);
    }
    void CollectItems(const std::vector<sv::Item> &list)
    {
        for (const auto &i : list)
        {
            if (i.id && *i.id != sv::kNoObject)
                items.emplace(*i.id, &i);
            Use(i.id);
        }
    }
    void CollectItems(const sv::Opt<std::vector<sv::Item>> &list)
    {
        if (list)
            CollectItems(*list);
    }
    void CollectCreature(const sv::Creature &c)
    {
        if (c.id && *c.id != sv::kNoObject)
            creatures.emplace(*c.id, &c);
        Use(c.id);
        CollectItems(c.equipment);
        CollectItems(c.backpack);
        CollectItems(c.plotItems);
    }
    void Collect()
    {
        if (before.hero)
            CollectCreature(*before.hero);
        if (before.party)
        {
            for (const auto &c : before.party->pool)
                CollectCreature(c);
            CollectItems(before.party->backpack);
            CollectItems(before.party->plotItems);
        }
        for (const auto &a : before.areas)
        {
            for (const auto &c : a.creatures)
                CollectCreature(c);
            for (const auto &p : a.placeables)
            {
                if (p.id && *p.id != sv::kNoObject)
                    placeables.emplace(*p.id, &p);
                Use(p.id);
                CollectItems(p.items);
            }
            for (const auto &t : a.triggers)
            {
                if (t.id && *t.id != sv::kNoObject)
                    triggers.emplace(*t.id, &t);
                Use(t.id);
                for (const auto &s : t.sounds)
                    Use(s.id);
            }
            for (const auto &s : a.sounds)
                Use(s.id);
            for (const auto &w : a.waypoints)
            {
                if (w.id && *w.id != sv::kNoObject)
                    waypoints.emplace(*w.id, &w);
                Use(w.id);
            }
            for (const auto &s : a.stores)
            {
                Use(s.id);
                CollectItems(s.items);
            }
            // The sound objects (a sounds region's too) and areas of effect, which read their ObjectID (0x007C2BE0,
            // 0x0079A620, 0x0067E0D0): their ids are in use, and a write that gives the list again keeps them.
            const auto own = [&](uint32_t id) {
                if (id != 0 && id != sv::kNoObject)
                {
                    used.insert(id);
                    owned.insert(id);
                }
            };
            for (const auto &s : a.sounds)
                own(s.id);
            for (const auto &t : a.triggers)
                for (const auto &s : t.sounds)
                    own(s.id);
            for (const auto &e : a.aoes)
                if (e.id)
                    own(*e.id);
        }
        for (const auto &pool : before.idPools)
            if (pool.group == 0)
                lastId = std::max(lastId, pool.lastId);
        for (const auto id : used)
            lastId = std::max(lastId, id);
        lastEffect = before.state.effectStartingId;
    }

    // The id of an object the file has under it, given again: kept the first time; else as `Claim`.
    uint32_t Keep(uint32_t want)
    {
        if (owned.erase(want) != 0)
            return want;
        return Claim(want);
    }

    // The id a new object takes: its own where nothing in the file has it, else the next of the world database's.
    uint32_t Claim(uint32_t want)
    {
        // Paragon numbers what it makes from 0x7F000000, far from the game's database: those are renumbered.
        if (want != 0 && want != sv::kNoObject && want < 0x7F000000u && !used.contains(want))
        {
            used.insert(want);
            lastId = std::max(lastId, want);
            claimedMax = std::max(claimedMax, want);
            return want;
        }
        do
            ++lastId;
        while (used.contains(lastId));
        used.insert(lastId);
        claimedMax = std::max(claimedMax, lastId);
        ++renumbered;
        return lastId;
    }
};

void PutData(sv::DataArrays &d, const dl_sv_data &v)
{
    Assign(d.ints, v.ints, v.int_count);
    Assign(d.floats, v.floats, v.float_count);
    Assign(d.bools, v.bools, v.bool_count);
    Assign(d.objects, v.objects, v.object_count);
    d.strings.clear();
    for (const auto s : Span(v.strings, v.string_count))
        d.strings.push_back(Wide(s));
    d.vectors.clear();
    for (uint32_t i = 0; i < v.vector_count && v.vectors; ++i)
        d.vectors.push_back({v.vectors[i * 3], v.vectors[i * 3 + 1], v.vectors[i * 3 + 2]});
    d.quaternions.clear();
    for (uint32_t i = 0; i < v.quaternion_count && v.quaternions; ++i)
        d.quaternions.push_back(
            {v.quaternions[i * 4], v.quaternions[i * 4 + 1], v.quaternions[i * 4 + 2], v.quaternions[i * 4 + 3]});
}

bool SameData(const sv::DataArrays &d, const dl_sv_data &v)
{
    const auto ints = Span(v.ints, v.int_count);
    const auto objects = Span(v.objects, v.object_count);
    return d.ints.size() == ints.size() && std::equal(d.ints.begin(), d.ints.end(), ints.begin()) &&
           d.objects.size() == objects.size() && std::equal(d.objects.begin(), d.objects.end(), objects.begin()) &&
           d.floats.size() == v.float_count && d.strings.size() == v.string_count;
}

// `add`: a variable the file lacks is added (always for a new object; for the others only the campaign's and the
// areas' non-default ones: Paragon materialises every local its template declares, the file keeps those a script set).
void SyncVars(std::vector<sv::Variable> &vars, std::span<const dl_sv_var> views, bool add = false)
{
    for (const auto &v : views)
    {
        const std::wstring name = Wide(v.name);
        sv::VariableValue value;
        switch (v.kind)
        {
        case 0:
            value = sv::VariableValue(std::in_place_index<0>, v.int_value);
            break;
        case 1:
            value = sv::VariableValue(std::in_place_index<1>, v.float_value);
            break;
        case 2:
            value = sv::VariableValue(std::in_place_index<2>, Wide(v.text));
            break;
        case 3:
            value = sv::VariableValue(std::in_place_index<3>, sv::ObjectId{v.object_value});
            break;
        default:
            value = sv::VariableValue(std::in_place_index<4>, sv::ResRef{Wide(v.text)});
            break;
        }
        const auto at = std::find_if(vars.begin(), vars.end(), [&](const auto &x) { return SameText(x.name, name); });
        if (at == vars.end())
        {
            // A variable the file lacks is added only with a value that is not the default's: Paragon holds every
            // local it was given, the file keeps those a script set (and the game loads only declared names).
            const bool plain = (v.kind == 0 && v.int_value == 0) || (v.kind == 1 && v.float_value == 0) ||
                               (v.kind == 2 && (!v.text || !*v.text)) ||
                               (v.kind == 3 && (v.object_value == 0 || v.object_value == sv::kNoObject)) ||
                               (v.kind == 4 && (!v.text || !*v.text));
            if (!add || plain)
                continue;
            sv::Variable made;
            made.name = name;
            made.value = std::move(value);
            vars.push_back(std::move(made));
        }
        else if (at->value.index() == value.index())
            at->value = std::move(value);
    }
}

// The effects are the views' (an effect gone from the object is gone); one the file has keeps what Paragon does not
// carry, and takes its clock.
void SyncEffects(std::vector<sv::Effect> &effects, std::span<const dl_sv_effect> views, WriteCtx &ctx)
{
    std::vector<sv::Effect> out;
    std::vector<bool> taken(effects.size());
    for (const auto &v : views)
    {
        // An effect of that id the list has and no view took yet (ids repeat in a file).
        std::size_t at = 0;
        while (at < effects.size() && (taken[at] || effects[at].id != v.id))
            ++at;
        const bool make = at == effects.size();
        if (!make)
            taken[at] = true;
        sv::Effect e = make ? sv::Effect{} : effects[at];
        if (make)
        {
            e.id = v.id;
            e.type = v.type;
            e.durationType = v.duration_type;
            e.duration = v.duration;
            e.animation = v.animation;
            e.creator = v.creator;
            e.abilityId = v.ability;
            e.flags = v.flags;
            if (v.priority != 0)
                e.priority = v.priority;
            PutData(e.engineData, v.engine);
            PutData(e.data, v.data);
            ctx.lastEffect = std::max(ctx.lastEffect, v.id + 1);
        }
        if (make || v.time_index > 0)
            e.timeIndex = v.time_index;
        out.push_back(std::move(e));
    }
    effects = std::move(out);
}

void PutCommand(sv::Command &c, const dl_sv_command &v)
{
    c.commandId = v.type;
    c.isStatic = v.is_static;
    c.playerIssued = v.player_issued;
    PutData(c.data, v.data);
}

void PutSubaction(sv::Subaction &s, const dl_sv_subaction &v)
{
    s.id = v.id;
    s.coreSubaction = v.flag;
    s.coreInterruptable = v.interruptable;
    s.timeIndex = v.time_index;
    s.lastTimeIndex = v.last_time_index;
    s.length = v.length;
    s.startTime = v.start_time;
    PutData(s.data, v.data);
}

// An object's command queue and the one under way. The queue is the views', by place; the command under way keeps its
// sub-actions where it is the one the file has (Paragon carries none of its own), else they are cleared.
template <class View> void PutQueue(std::vector<sv::Command> &commands, std::optional<sv::ActionQueue> &queue, const View &v)
{
    std::vector<sv::Command> out;
    const auto views = Span(v.commands, v.command_count);
    for (std::size_t i = 0; i < views.size(); ++i)
    {
        sv::Command c = i < commands.size() ? commands[i] : sv::Command{};
        PutCommand(c, views[i]);
        out.push_back(std::move(c));
    }
    commands = std::move(out);
    const auto subs = Span(v.subactions, v.subaction_count);
    if (v.current_command)
    {
        if (!queue)
            queue.emplace();
        const bool same = queue->current && queue->current->commandId == v.current_command->type &&
                          SameData(queue->current->data, v.current_command->data);
        if (!queue->current)
            queue->current.emplace();
        PutCommand(*queue->current, *v.current_command);
        if (!v.has_action_queue && !same)
            queue->subactions.clear();
    }
    else if (queue)
    {
        queue->current.reset();
        if (!v.has_action_queue)
            queue->subactions.clear();
    }
    if (queue && v.has_action_queue)
    {
        std::vector<sv::Subaction> list;
        for (std::size_t i = 0; i < subs.size(); ++i)
        {
            sv::Subaction s = i < queue->subactions.size() ? queue->subactions[i] : sv::Subaction{};
            PutSubaction(s, subs[i]);
            list.push_back(std::move(s));
        }
        queue->subactions = std::move(list);
    }
}

void PutItem(WriteCtx &ctx, sv::Item &it, const dl_sv_item &v, bool make)
{
    if (make)
    {
        it.id = ctx.Claim(v.id);
        it.templateResRef = Wide(v.template_resref);
        it.cost = v.cost;
        it.baseCost = v.base_cost;
        it.abilityId = static_cast<uint32_t>(v.ability);
    }
    Put(it.tag, Wide(v.tag), make);
    Put(it.stackSize, v.stack, make);
    Put(it.craftingRecipeId, v.crafting_recipe, make);
    Put(it.droppable, v.droppable, make);
    Put(it.damaged, v.damaged, make);
    Put(it.irremovable, v.irremovable, make);
    Put(it.indestructible, v.indestructible, make);
    Put(it.stealable, v.stealable, make);
    Put(it.infinite, v.infinite, make);
    Put(it.plot, v.plot, make);
    Put(it.materialType, v.material, make);
    Assign(it.properties, v.properties, v.property_count);
    Assign(it.propertyPowers, v.powers, v.power_count);
    Assign(it.propertyEffectIds, v.property_effects, v.property_effect_count);
    Assign(it.propertyVfxIds, v.property_vfx, v.property_vfx_count);
    if (v.has_current_vfx_property)
        Put(it.currentVfxPropertyId, v.current_vfx_property, make);
    if (v.has_current_vfx_power)
        Put(it.currentVfxPropertyPower, static_cast<uint32_t>(v.current_vfx_power), make);
    if (v.has_heraldry)
        Put(it.field16237, static_cast<uint8_t>(v.heraldry), make);
    it.subitemResRefs.clear();
    for (const auto s : Span(v.subitems, v.subitem_count))
        it.subitemResRefs.push_back(Wide(s));
    SyncVars(it.variables, Span(v.vars, v.var_count), make);
    SyncEffects(it.effects, Span(v.effects, v.effect_count), ctx);
}

// A list of items: the views', each the file's item of that id (wherever it was) with Paragon's fields laid over, or
// a new one. Equipment is placed by the view (slot, weapon set); a container's own place is kept for an item the
// container had, and a new one takes the next place. A container item's Position y is its StackingGroupID (item +0x600,
// ItemContainer::Save 0x00761D10): the view's, kept as read, 0 for an item made in play.
void SyncItems(WriteCtx &ctx, std::vector<sv::Item> &list, std::span<const dl_sv_item> views, bool equipment)
{
    std::unordered_set<uint32_t> here;
    float next = 0;
    for (const auto &i : list)
    {
        if (i.id)
            here.insert(*i.id);
        if (i.position)
            next = std::max(next, i.position->x + 1);
    }
    std::vector<sv::Item> out;
    std::vector<bool> taken(list.size());
    for (const auto &v : views)
    {
        // The list's own item of that id first (ids repeat in a file), else any the file has.
        std::size_t at = 0;
        while (at < list.size() && (taken[at] || !list[at].id || *list[at].id != v.id))
            ++at;
        const bool own = at < list.size();
        if (own)
            taken[at] = true;
        const auto old = ctx.items.find(v.id);
        const bool make = !own && old == ctx.items.end();
        sv::Item it = own ? list[at] : make ? sv::Item{} : *old->second;
        PutItem(ctx, it, v, make);
        if (equipment)
            it.position = V3(v.position);
        else
        {
            if (make || !own)
                it.position = sv::Vec3{next++, 0, 0};
            if (it.position)
                it.position->y = v.position[1];
        }
        if (make)
            ++ctx.created;
        out.push_back(std::move(it));
    }
    list = std::move(out);
}

void SyncItems(WriteCtx &ctx, sv::Opt<std::vector<sv::Item>> &list, std::span<const dl_sv_item> views, bool equipment,
               bool make)
{
    if (!list && !make && views.empty())
        return;
    if (!list)
        list.emplace();
    SyncItems(ctx, *list, views, equipment);
}

void PutStats(std::vector<sv::Stat> &stats, std::span<const dl_sv_stat> views)
{
    for (const auto &v : views)
    {
        const auto at = std::find_if(stats.begin(), stats.end(), [&](const auto &s) { return s.index == v.property; });
        if (at == stats.end())
            continue;
        Put(at->base, v.base, false);
        Put(at->modifier, v.modifier, false);
        if (v.has_current)
            Put(at->current, v.current, false);
        if (v.has_regen)
            Put(at->regen, v.regen, true);
        if (v.has_combat_regen)
            Put(at->combatRegen, v.combat_regen, true);
    }
}

// The party creature's two module lists (16339, 16340; DAOLib dev/SAVES.md, "The module lists"; the writers are
// GetModuleListWithCurrent 0x0062A3B0 and GetModuleOverrideListWithCurrent 0x0062A560). The first, a ";"-ended list of the
// module names the character has played under, gets the current one if it lacks it. The second gets the module's tag ("SP")
// appended on every write of the engine; here only on a new write (a blank's), as a rewrite of a file leaves it as it is.
void PutModuleLists(const WriteCtx &ctx, sv::Stats &s, const dl_sv_creature &v)
{
    const std::wstring tag = L"SP;";
    // What the model holds (an imported hero's history, read from its file) is the base the two writers add to.
    if (v.module_names && *v.module_names)
        s.field16339 = Wide(v.module_names);
    if (v.module_overrides && *v.module_overrides)
        s.field16340 = Wide(v.module_overrides);
    // The current module is the campaign's resource ("single player", or an add-in's name).
    if (!ctx.module.empty())
    {
        const std::wstring module = ctx.module + L";";
        std::wstring &names = s.field16339.emplace(s.field16339.value_or(L""));
        if (names.find(module) == std::wstring::npos)
            names += module;
    }
    if (ctx.fresh)
        s.field16340 = s.field16340.value_or(L"") + tag;
}

// The quick bars Paragon holds laid on a party member's stats (a CPS1): the five lists (SavegameQuickslots, then 1 to 4),
// each slot with its ability, its item's tag and template (the slot's copies, kept when the item is gone) and its number,
// which the writer 0x0062B1E0 always writes; the bar shown and the lock (DAOLib dev/GUI.md, "The quickbar"). Each list
// keeps the file's elements by place. An element that is not a CPS1 has no quick bar lists: left, with a note.
void PutQuickbars(WriteCtx &ctx, sv::Stats &s, const dl_sv_creature &v, const std::wstring &templ, bool hero)
{
    if (!v.has_quickbar)
        return;
    if (!s.hasQuickbar)
    {
        ctx.notes.push_back("quick bars of " + Utf8(templ) + " not written: its stats element is not a party member's");
        return;
    }
    std::array<std::vector<sv::Quickslot>, 5> bars;
    for (const auto &q : Span(v.quickslots, v.quickslot_count))
    {
        if (q.bar < 0 || q.bar >= static_cast<int32_t>(bars.size()))
            continue;
        auto &to = bars[static_cast<std::size_t>(q.bar)];
        const auto &old = s.quickslots[static_cast<std::size_t>(q.bar)];
        sv::Quickslot slot;
        slot.source = to.size() < old.size() ? old[to.size()].source : sv::kNoSource;
        slot.ability = static_cast<uint32_t>(q.ability);
        slot.itemTag = Wide(q.item_tag);
        slot.templateResRef = Wide(q.template_resref);
        // A slot without a number stays without one (the file's; DAOLib #248); Paragon's own always have one.
        if (q.has_number)
            slot.number = static_cast<int8_t>(q.number);
        to.push_back(std::move(slot));
    }
    s.quickslots = std::move(bars);
    if (hero)
        PutModuleLists(ctx, s, v);
    else
    {
        // A member's own lists stand as the file had them (the engine's writers add to the hero's party creature only).
        if (v.module_names && *v.module_names)
            s.field16339 = Wide(v.module_names);
        if (v.module_overrides && *v.module_overrides)
            s.field16340 = Wide(v.module_overrides);
    }
    s.currentQbar = static_cast<uint32_t>(v.current_quickbar);
    s.lockQbar = static_cast<int8_t>(v.quickbar_locked != 0);
    s.autoLevelUp = static_cast<int8_t>(v.auto_level_up);
}

// The stat of that property in any creature's lists of the original, preferring a creature of that template: its
// kind (SMPL, ATTR or DPLT) and the members only a real save has (the regenerations) are taken from it, and its
// values changed (issue #145).
const sv::Stat *ReferenceStat(const WriteCtx &ctx, const std::wstring &templateResRef, int32_t property)
{
    for (const auto pass : {0, 1})
        for (const auto &entry : ctx.creatures)
        {
            const sv::Creature *c = entry.second;
            if (!c->stats || (pass == 0 && !SameText(c->templateResRef.value_or(L""), templateResRef)))
                continue;
            for (const auto *list : {&c->stats->stats, &c->stats->heroicStats})
                for (const auto &s : *list)
                    if (s.index == property)
                        return &s;
        }
    return nullptr;
}

// A stats element for a creature whose file has none (the template's apply): a full one, since a present list
// replaces the template's (issue #145). Where a real creature of the same template is in the original, its element is
// the start (its types, its regenerations, every property the template has), with Paragon's values laid over it and
// Paragon's other properties and abilities added. Without one, the element is built from what Paragon holds, each
// stat of the kind the original gives that property elsewhere, else by what Paragon has (a current value: depletable;
// a modifier: attribute), and it is left out when a depletable has no base (it would read as empty).
void BuildStats(WriteCtx &ctx, sv::Creature &c, const dl_sv_creature &v)
{
    const std::wstring templ = c.templateResRef.value_or(L"");
    sv::Stats s;
    bool seeded = false;
    for (const auto &entry : ctx.creatures)
        if (entry.second->stats && SameText(entry.second->templateResRef.value_or(L""), templ))
        {
            s = *entry.second->stats;
            for (auto *list : {&s.stats, &s.heroicStats, &s.heroicPartyStats})
                for (auto &st : *list)
                    st.source = sv::kNoSource;
            for (auto &bar : s.quickslots)
                for (auto &q : bar)
                    q.source = sv::kNoSource;
            seeded = true;
            break;
        }
    bool bare = false;
    const auto lay = [&](std::vector<sv::Stat> &to, std::span<const dl_sv_stat> views) {
        for (const auto &view : views)
        {
            auto at = std::find_if(to.begin(), to.end(), [&](const auto &x) { return x.index == view.property; });
            if (at == to.end())
            {
                sv::Stat st;
                if (const auto *ref = ReferenceStat(ctx, templ, view.property))
                {
                    st.kind = ref->kind;
                    st.combatRegen = ref->combatRegen;
                    st.regen = ref->regen;
                }
                else
                    st.kind = view.has_current ? sv::Stat::Kind::Depletable
                              : view.modifier != 0 ? sv::Stat::Kind::Attribute
                                                   : sv::Stat::Kind::Simple;
                st.index = static_cast<uint16_t>(view.property);
                st.base = view.base;
                if (st.kind != sv::Stat::Kind::Simple)
                    st.modifier = view.modifier;
                if (st.kind == sv::Stat::Kind::Depletable)
                    st.current = view.has_current ? view.current : view.base;
                if (st.kind == sv::Stat::Kind::Depletable && view.base == 0 && !seeded)
                    bare = true;
                if (view.has_regen)
                    st.regen = view.regen;
                if (view.has_combat_regen)
                    st.combatRegen = view.combat_regen;
                to.push_back(std::move(st));
                continue;
            }
            // Paragon holds a property it never set as 0 (a health only damaged has no base): the template's stays.
            if (view.base != 0 || !at->base || *at->base == 0)
                Put(at->base, view.base, false);
            if (view.modifier != 0 || !at->modifier || *at->modifier == 0)
                Put(at->modifier, view.modifier, false);
            if (view.has_current)
                Put(at->current, view.current, false);
            if (view.has_regen)
                Put(at->regen, view.regen, true);
            if (view.has_combat_regen)
                Put(at->combatRegen, view.combat_regen, true);
        }
    };
    // The hero and a pool member are a CPS1, with a quick bar.
    s.hasQuickbar = c.kind != sv::Creature::Kind::Area;
    lay(s.stats, Span(v.stats, v.stat_count));
    lay(s.heroicStats, Span(v.heroic_stats, v.heroic_stat_count));
    lay(s.heroicPartyStats, Span(v.heroic_party_stats, v.heroic_party_stat_count));
    if (bare)
    {
        ctx.notes.push_back("stats of " + Utf8(templ) +
                            " not written: no real creature of the template to start from, and a depletable has no base");
        return;
    }
    std::unordered_set<uint32_t> known(s.spells.begin(), s.spells.end());
    known.insert(s.talents.begin(), s.talents.end());
    known.insert(s.skills.begin(), s.skills.end());
    for (const auto a : Span(v.spells, v.spell_count))
        if (known.insert(static_cast<uint32_t>(a)).second)
            s.spells.push_back(static_cast<uint32_t>(a));
    for (const auto a : Span(v.talents, v.talent_count))
        if (known.insert(static_cast<uint32_t>(a)).second)
            s.talents.push_back(static_cast<uint32_t>(a));
    for (const auto a : Span(v.skills, v.skill_count))
        if (known.insert(static_cast<uint32_t>(a)).second)
            s.skills.push_back(static_cast<uint32_t>(a));
    Assign(s.modalAbilities, v.modal_abilities, v.modal_ability_count);
    PutQuickbars(ctx, s, v, templ, c.kind == sv::Creature::Kind::Hero);
    c.stats = std::move(s);
    ctx.notes.push_back("stats written in full for " + Utf8(templ) + " (" + std::to_string(v.stat_count) +
                        " properties of Paragon's, " +
                        (seeded ? "over a real creature's element" : "built, none of the template to start from") + ")");
}

// A list of tactics rows by place, each keeping what the file has of its row.
void PutTactics(std::vector<sv::TacticEntry> &rows, std::span<const dl_sv_tactic_entry> views)
{
    std::vector<sv::TacticEntry> out;
    for (std::size_t i = 0; i < views.size(); ++i)
    {
        const auto &e = views[i];
        sv::TacticEntry t;
        if (i < rows.size())
            t.source = rows[i].source;
        const auto none = [](uint32_t id) { return id == 0 || id == sv::kNoObject; };
        t.targetObject = e.target_object;
        t.conditionObject = e.condition_object;
        if (i < rows.size())
        {
            // 0 and -1 both mean no object: the file's own is kept.
            if (none(e.target_object) && none(rows[i].targetObject))
                t.targetObject = rows[i].targetObject;
            if (none(e.condition_object) && none(rows[i].conditionObject))
                t.conditionObject = rows[i].conditionObject;
        }
        t.enabled = e.enabled;
        t.target = e.target;
        t.condition = e.condition;
        t.command = e.command;
        t.commandParam = e.command_param;
        t.commandItemTag = Wide(e.item_tag);
        t.commandItemResRef = Wide(e.item_resref);
        out.push_back(std::move(t));
    }
    rows = std::move(out);
}

// A creature: Paragon's live state over the file's, or all of it over a new one.
void PutCreature(WriteCtx &ctx, sv::Creature &c, const dl_sv_creature &v, bool make)
{
    if (make)
    {
        c.id = ctx.Claim(v.id);
        c.templateResRef = Wide(v.template_resref);
    }
    Put(c.tag, Wide(v.tag), make);
    Put(c.position, V3(v.position), make);
    PutTurn(c.orientation, v.orientation, make);
    Put(c.active, v.active, make);
    Put(c.partyMembers, static_cast<int8_t>(v.follower_state), make);
    Put(c.nonPartyMembers, static_cast<int8_t>(v.non_party), make);
    Put(c.partySubstate, v.follower_substate, make);
    Put(c.partyLocked, v.follower_locked, make);
    Put(c.partyFollow, v.follower_follow, make);
    if (make)
        c.eventScript = Wide(v.event_script);
    if (v.name && *v.name)
    {
        // The name is written with its reference (the talk-table string it replaces): the model's, else the hero's
        // default_player template's name (215786, "Jaden") or none. [I] that character creation leaves the template's.
        if (make && !c.nameStrref)
            c.nameStrref = v.has_name_strref ? v.name_strref
                           : c.kind == sv::Creature::Kind::Hero ? 215786u
                                                                : sv::kNoStrref;
        Put(c.nameText, Wide(v.name), make);
    }
    Put(c.immortal, v.immortal, make);
    Put(c.plot, v.plot, make);
    Put(c.plotGiver, v.plot_giver, make);
    Put(c.groupId, static_cast<uint32_t>(v.group), make);
    Put(c.teamId, v.team, make);
    Put(c.race, static_cast<uint8_t>(v.race), make);
    Put(c.rank, static_cast<uint32_t>(v.rank), make);
    Put(c.stealth, static_cast<uint8_t>(v.stealth), make);
    // ItemsScaled (+0xCC4, 16474), written by the engine's creature save 0x006B2825 (DAOLib dev/SAVE_WRITER.md).
    Put(c.itemsScaled, v.items_scaled, make);
    Put(c.interactive, v.interactive, make);
    Put(c.trackable, v.trackable, make);
    Put(c.roamRadius, v.roam_radius, false);
    Put(c.roamCenter, V3(v.roam_center), false);
    // A pool member (CreaturePoolRef, +0xB60): its pool's name (0x405E) and whether it is free (0x405F, the byte at the pool
    // object's +0x1C), written wherever the creature has a pool, the original's or not.
    if (v.pool_name != nullptr && v.pool_name[0] != '\0')
        Put(c.poolName, Wide(v.pool_name), true);
    if (v.pool_available >= 0)
        Put(c.poolAvailable, static_cast<std::uint8_t>(v.pool_available != 0), true);
    // A corpse's clock and its bag (SavegameCreatureTimeBeforeDecay's TimeSinceDeath 16481, BodybagId 16600).
    Put(c.timeSinceDeath, v.time_since_death, false);
    if (v.body_bag_id >= 0)
        Put(c.bodybagId, static_cast<uint32_t>(v.body_bag_id), true);
    if (make)
    {
        // What capture.rs fixes, given to a creature the file has not.
        Put(c.importance, v.importance, true);
        Put(c.noPermDeath, v.no_perm_death, true);
        Put(c.timeSinceDeath, v.time_since_death, true);
        Put(c.controllable, v.controllable, true);
        Put(c.poolName, Wide(v.pool_name), true);
        // What the model holds that a creature of the file would already have: its look, ranks and portrait camera,
        // and the values of a creature the engine made (the label is the kind's: APP1 the hero's, APL1 a pool
        // member's, APC1 an area's).
        sv::Appearance look;
        look.label = c.kind == sv::Creature::Kind::Hero ? "APP1" : c.kind == sv::Creature::Kind::Pool ? "APL1" : "APC1";
        if (v.has_appearance_type)
            look.type = static_cast<uint16_t>(v.appearance_type);
        if (v.has_appearance_gender)
            look.gender = static_cast<uint8_t>(v.appearance_gender);
        if (v.has_appearance_original)
            look.originalType = static_cast<uint16_t>(v.appearance_original);
        look.gore = v.gore;
        look.decapitated = v.decapitated;
        if (v.heraldry_count)
            look.heraldryVariation = std::vector<std::uint8_t>(v.heraldry, v.heraldry + v.heraldry_count);
        look.morphName = Wide(v.morph_name);
        // The seven bytes a hero's armour variation is saved with (a real save's hero; the party's creatures have 0xFF
        // after the first), where the model has none. [I]
        if (!look.heraldryVariation && c.kind != sv::Creature::Kind::Area)
            look.heraldryVariation = std::vector<std::uint8_t>{0, 0, 0, 0, 0, 0, 255};
        // An area creature's, seven 0xFF (18 of 18 that have any, in one real save). [I]
        else if (!look.heraldryVariation)
            look.heraldryVariation = std::vector<std::uint8_t>(7, 255);
        if (!c.appearance)
            c.appearance = std::move(look);
        // What a creature the engine made holds that the model keeps no value of: the engine's fresh struct (every
        // scalar not set is 0xFF in it, DAOLib dev/SAVE_WRITER.md), as the hero and pool members of a real save have
        // them. [I] from one real save's hero.
        if (!c.bodybagId)
            c.bodybagId = 0xFFFFFFFFu;
        // A creature of an area holds its own backpack: 96 slots unless a script changed it (every one of a real save has 96).
        if (c.kind == sv::Creature::Kind::Area && !c.maxItems)
            c.maxItems = 96;
        // And may change its equipment (2214 of 2214 in a real save).
        if (c.kind == sv::Creature::Kind::Area && !c.canChangeEquipment)
            c.canChangeEquipment = static_cast<uint8_t>(1);
        if (c.kind != sv::Creature::Kind::Area)
        {
            Put(c.maxItems, -1, true);
            Put(c.money, -1, true);
            Put(c.canChangeEquipment, static_cast<uint8_t>(1), true);
            Put(c.heartbeatInterval, 1.0f, true);
        }
        if (v.class_rank_count && !c.classRanks)
        {
            std::vector<sv::ClassRank> ranks;
            for (uint32_t i = 0; i < v.class_rank_count; ++i)
            {
                sv::ClassRank r;
                r.classId = static_cast<uint32_t>(v.class_ranks[i * 2]);
                r.rank = static_cast<uint32_t>(v.class_ranks[i * 2 + 1]);
                ranks.push_back(r);
            }
            c.classRanks = std::move(ranks);
        }
        if (v.has_name_strref)
            Put(c.nameStrref, v.name_strref, true);
        if (v.sound_set && *v.sound_set)
            Put(c.playerSoundSet, Wide(v.sound_set), true);
        Put(c.canLevelUp, static_cast<int8_t>(c.kind != sv::Creature::Kind::Area ? -1 : v.can_level_up), true);
    }
    if (make && c.kind == sv::Creature::Kind::Hero && !v.has_portrait)
    {
        // The default row of portraits.gda (DAOLib dev/GUI.md): the camera a hero not yet framed has. [I] that the engine
        // saves the row's values for a new hero (a real save's hero has them).
        sv::Portrait p;
        p.pitch = -7.5f;
        p.yaw = 23.5f;
        p.tint = 1.0f;
        p.expression = 0.0f;
        p.distance = 0.675f;
        p.positionH = 0.007f;
        p.positionV = 0.038f;
        c.portrait = p;
    }
    if (v.has_portrait)
    {
        sv::Portrait p;
        if (c.portrait)
            p = *c.portrait;
        p.pitch = v.portrait[0];
        p.yaw = v.portrait[1];
        p.tint = v.portrait[2];
        p.expression = v.portrait[3];
        p.distance = v.portrait[4];
        p.positionH = v.portrait[5];
        p.positionV = v.portrait[6];
        c.portrait = p;
    }
    if (c.stats && v.has_stats)
    {
        auto &s = *c.stats;
        PutStats(s.stats, Span(v.stats, v.stat_count));
        PutStats(s.heroicStats, Span(v.heroic_stats, v.heroic_stat_count));
        PutStats(s.heroicPartyStats, Span(v.heroic_party_stats, v.heroic_party_stat_count));
        // The abilities Paragon holds as one set: those the file has stay where they are, the others join the talents.
        std::unordered_set<uint32_t> known(s.spells.begin(), s.spells.end());
        known.insert(s.talents.begin(), s.talents.end());
        known.insert(s.skills.begin(), s.skills.end());
        for (const auto a : Span(v.talents, v.talent_count))
            if (known.insert(static_cast<uint32_t>(a)).second)
                s.talents.push_back(static_cast<uint32_t>(a));
        Assign(s.modalAbilities, v.modal_abilities, v.modal_ability_count);
        PutQuickbars(ctx, s, v, c.templateResRef.value_or(L""), c.kind == sv::Creature::Kind::Hero);
    }
    else if (!c.stats && v.has_stats && v.stat_count)
        BuildStats(ctx, c, v);
    // The hero's head, a morph file (SavegamePlayerMorph, 16950): the engine writes the head character creation made into
    // the player character as one (0x00803000) and the model builder reads it back on a load (BuildAppearanceModel,
    // 0x006C0DE0); the appearance's MorphName (16328) is left as the file has it (empty in the game's own saves).
    if (v.morph_size)
        Assign(c.playerMorph, v.morph, v.morph_size);
    Put(c.activeSet, static_cast<uint32_t>(v.equipment_set), make);
    SyncItems(ctx, c.equipment, Span(v.equipment, v.equipment_count), true, make);
    SyncItems(ctx, c.backpack, Span(v.backpack, v.backpack_count), false, false);
    SyncEffects(c.effects, Span(v.effects, v.effect_count), ctx);
    SyncVars(c.variables, Span(v.vars, v.var_count), make);
    PutQueue(c.commands, c.actionQueue, v);
    if (v.tactics)
    {
        const auto &t = *v.tactics;
        if (!c.tactics)
            c.tactics.emplace();
        c.tactics->enabled = t.enabled;
        c.tactics->dirty = t.dirty;
        c.tactics->presetType = t.preset_type;
        c.tactics->presetIndex = t.preset_index;
        PutTactics(c.tactics->entries, Span(t.entries, t.entry_count));
        Assign(c.tactics->presetList, t.preset_list, t.preset_count);
        std::vector<std::vector<sv::TacticEntry>> custom;
        const auto lists = Span(t.custom, t.custom_count);
        for (std::size_t i = 0; i < lists.size(); ++i)
        {
            std::vector<sv::TacticEntry> rows =
                i < c.tactics->custom.size() ? c.tactics->custom[i] : std::vector<sv::TacticEntry>{};
            PutTactics(rows, Span(lists[i].entries, lists[i].entry_count));
            custom.push_back(std::move(rows));
        }
        c.tactics->custom = std::move(custom);
        c.tacticsHasTable = 1;
    }
}

void PutPlaceable(WriteCtx &ctx, sv::Placeable &p, const dl_sv_placeable &v, bool make)
{
    if (make)
    {
        p.id = ctx.Claim(v.id);
        p.templateResRef = Wide(v.template_resref);
    }
    Put(p.tag, Wide(v.tag), make);
    Put(p.position, V3(v.position), make);
    PutTurn(p.orientation, v.orientation, make);
    Put(p.state, static_cast<uint16_t>(v.state), make);
    Put(p.useable, v.useable, make);
    Put(p.active, v.active, make);
    Put(p.immortal, v.immortal, make);
    Put(p.plot, v.plot, make);
    Put(p.plotGiver, v.plot_giver, make);
    Put(p.health, static_cast<int32_t>(v.health), make);
    // The script (`CCObject::SaveToStruct` 0x00697EE0), the name's string and the class's fields (`CCPlaceable::SaveToStruct`
    // 0x0074D600, MaxItems by `ListItemLocation::SaveItemList` 0x007CA810 at 0x007CA840) are written on every save, each
    // where the struct has the field: a struct the file has takes the model's values too, not only one made here (#512,
    // #543: a placeable of an area left in this game, whose record is all that is written).
    Put(p.eventScript, Wide(v.event_script), make);
    if (v.has_name_strref)
        Put(p.nameStrref, v.name_strref, make);
    Put(p.teamId, v.team, make);
    Put(p.maxHealth, static_cast<int32_t>(v.max_health), make);
    if (make || v.has_max_items)
        Put(p.maxItems, v.max_items, make);
    Put(p.treasureGroup, v.treasure_group, make);
    Put(p.rank, v.rank, make);
    Put(p.pickLock, v.pick_lock, make);
    Put(p.trapDetected, v.trap_detected, make);
    if (v.has_detect_check)
        Put(p.detectCheck, v.detect_check, make);
    if (v.has_disarm_check)
        Put(p.disarmCheck, v.disarm_check, make);
    Put(p.isBodybag, v.body_bag, make);
    // The link always (0x0074D6BC, +0x664): none is -1, as 3337 of the 3345 placeables of a real save have it, so a link
    // cleared in play is not left as the file had it.
    if (v.lootable_object >= 0)
        Put(p.lootableObjectId, static_cast<uint32_t>(v.lootable_object), true);
    else
        Put(p.lootableObjectId, 0xFFFFFFFFu, make);
    if (v.lootable_appearance >= 0)
        Put(p.lootableCreatureAppearanceType, static_cast<uint16_t>(v.lootable_appearance), true);
    // `CCPlaceable::SaveToStruct` writes the object's +0x3CC wherever the struct has the field (0x0074D7C3).
    if (v.has_interaction_radius)
        Put(p.interactionRadius, v.interaction_radius, true);
    SyncItems(ctx, p.items, Span(v.items, v.item_count), false);
    SyncEffects(p.effects, Span(v.effects, v.effect_count), ctx);
    SyncVars(p.variables, Span(v.vars, v.var_count), make);
    PutQueue(p.commands, p.actionQueue, v);
}

// A sound object as the engine writes it (0x007C2970): every field, the orientation's w as 1.0. The base position and tag
// of a sound the file has stay as they are (the engine's load overrides both with the sound's own). One made here keeps the
// id the file gave it, where the file has a sound of that id (a sounds region made again, its trigger's id new: `Keep`).
void PutSound(WriteCtx &ctx, sv::Sound &s, const dl_sv_sound &v, bool make)
{
    if (make)
    {
        s.id = ctx.Keep(v.id);
        s.position = V3(v.position);
        s.tag = Wide(v.tag);
    }
    const std::wstring tag = Wide(v.tag);
    if ((s.soundTag.empty() ? s.tag : s.soundTag) != tag)
        s.soundTag = tag;
    s.name = Wide(v.name);
    s.active = v.active;
    s.soundPosition = V3(v.position);
    const auto q = Q4(v.orientation);
    s.soundOrientation = {q.x, q.y, q.z, 1.0F};
    s.volume = v.volume;
    s.pitch = v.pitch;
    s.fadeIn = v.fade_in;
    s.fadeOut = v.fade_out;
    s.maxDistanceMult = v.max_distance_mult;
    s.coneInside = v.cone_inside;
    s.coneOutside = v.cone_outside;
    s.coneVolume = v.cone_volume;
    s.priority = v.priority;
    s.occludable = v.occludable;
}

// A list of sound objects from the views, in their order: each the list's own of that id, else of that tag, with the
// views' fields laid over, or a new one. The list's others are gone (the engine writes every sound of the area or region).
void SyncSounds(WriteCtx &ctx, std::vector<sv::Sound> &list, std::span<const dl_sv_sound> views)
{
    std::vector<sv::Sound> out;
    std::vector<bool> taken(list.size());
    const auto find = [&](const auto &same) {
        for (std::size_t i = 0; i < list.size(); ++i)
            if (!taken[i] && same(list[i]))
                return i;
        return list.size();
    };
    for (const auto &v : views)
    {
        const std::wstring tag = Wide(v.tag);
        std::size_t at = v.id != 0 && v.id != sv::kNoObject ? find([&](const sv::Sound &s) { return s.id == v.id; })
                                                             : list.size();
        if (at == list.size())
            at = find([&](const sv::Sound &s) { return SameText(s.soundTag.empty() ? s.tag : s.soundTag, tag); });
        const bool make = at == list.size();
        sv::Sound s = make ? sv::Sound{} : list[at];
        if (!make)
            taken[at] = true;
        PutSound(ctx, s, v, make);
        if (make)
            ++ctx.created;
        out.push_back(std::move(s));
    }
    list = std::move(out);
}

// The audio fields of a trigger of the kinds that have them: the file's own kept where it has the field, else set only
// for a trigger made here, of the kind that has it (0x0079A450, 0x0079A600, 0x00799FA0).
void PutAudio(WriteCtx &ctx, sv::Trigger &t, const dl_sv_trigger &v, bool make)
{
    if (v.has_reverb)
        Put(t.reverbPreset, Wide(v.reverb), make);
    if (v.sound_count || (make && v.sounds))
        SyncSounds(ctx, t.sounds, Span(v.sounds, v.sound_count));
    if (v.has_music)
    {
        Put(t.musicEnterState, v.music_enter_state, make);
        Put(t.musicExitState, v.music_exit_state, make);
        Put(t.musicEnterDelay, v.music_enter_delay, make);
        Put(t.musicExitDelay, v.music_exit_delay, make);
    }
}

// An AOE1 as its writer 0x007E4C70 writes it (DAOLib dev/SAVE_WRITER.md, "AOEs"): every field the model holds, over the
// file's where it has the area of effect; one made here keeps the id the file gave it where it has one (`Keep`).
void PutAoe(WriteCtx &ctx, sv::AreaOfEffect &e, const dl_sv_aoe &v, bool make)
{
    if (make)
        e.id = ctx.Keep(v.id);
    Put(e.position, V3(v.position), make);
    PutTurn(e.orientation, v.orientation, make);
    Put(e.eventScript, Wide(v.event_script), make);
    Put(e.tag, Wide(v.tag), make);
    Put(e.aoeId, v.row, make);
    Put(e.shape, v.shape, make);
    Put(e.radius, v.radius, make);
    Put(e.width, v.width, make);
    Put(e.length, v.length, make);
    Put(e.creator, v.creator, make);
    Put(e.duration, v.duration_ms, make);
    Put(e.durationType, static_cast<std::uint8_t>(v.duration_type), make);
    Put(e.linked, v.linked, make);
    Put(e.abilityId, v.ability, make);
    Put(e.flags, v.flags, make);
    Put(e.stationary, v.stationary, make);
}

void PutTrigger(WriteCtx &ctx, sv::Trigger &t, const dl_sv_trigger &v, bool make)
{
    if (make)
    {
        t.id = ctx.Claim(v.id);
        t.label = v.kind ? v.kind : "TRGR";
        t.templateResRef = Wide(v.template_resref);
        for (uint32_t i = 0; i < v.point_count && v.geometry; ++i)
            t.geometry.push_back({v.geometry[i * 3], v.geometry[i * 3 + 1], v.geometry[i * 3 + 2]});
        // Its class (SavegameAreaTriggerType 16112, which CCTrigger::Create 0x0067A690 makes it by): the model's where it
        // knows it, its label then the class's (the writers' vtbl[115] constants, DAOLib dev/SAVE_WRITER.md "The trigger
        // base"); else the label's. Its kind's own fields are `PutAudio`'s.
        static const char *const labels[] = {"TRGR", "TRAT", "TRTP", "TRAR", "TRAV", "TRAM"};
        if (v.type >= 0 && v.type <= 5)
        {
            t.type = v.type;
            t.label = labels[v.type];
        }
        else
            for (int32_t kind = 1; kind <= 5; ++kind)
                if (t.label == labels[kind])
                    t.type = kind;
    }
    Put(t.tag, Wide(v.tag), make);
    Put(t.position, V3(v.position), make);
    PutTurn(t.orientation, v.orientation, make);
    Put(t.active, v.active, make);
    if (make)
        t.eventScript = Wide(v.event_script);
    SyncVars(t.variables, Span(v.vars, v.var_count), make);
    PutQueue(t.commands, t.actionQueue, v);
    PutAudio(ctx, t, v, make);
}

void PutWaypoint(WriteCtx &ctx, sv::Waypoint &w, const dl_sv_waypoint &v, bool make)
{
    if (make)
        w.id = ctx.Claim(v.id);
    Put(w.tag, Wide(v.tag), make);
    Put(w.position, V3(v.position), make);
    PutTurn(w.orientation, v.orientation, make);
    Put(w.active, v.active, make);
    // The note: its flag, and the rest as the engine's writer gives them (every waypoint of a real save has all four).
    // Without a note the rest is not read by the engine and a file's leftovers stay as they are.
    Put(w.mapNote, static_cast<std::uint8_t>(v.has_map_note ? 1 : 0), make);
    if (v.has_map_note || make)
    {
        Put(w.mapNoteEnabled, v.map_note_enabled, make);
        Put(w.mapNoteType, static_cast<std::uint32_t>(v.map_note_type), make);
        Put(w.mapNoteTextStrref, v.map_note_text, make);
    }
}

// A list of one kind of object: the views', each the file's of that id (in any area) with the views' fields laid
// over, or a new one; the file's objects the views lack are left out.
template <class T, class V, class Index, class F>
void SyncObjects(WriteCtx &ctx, std::vector<T> &list, std::span<const V> views, const Index &index, F put,
                 bool keepOthers = false)
{
    std::vector<T> out;
    std::unordered_set<uint32_t> kept;
    std::vector<bool> taken(list.size());
    for (const auto &v : views)
    {
        // The list's own object of that id first, else any the file has.
        std::size_t at = 0;
        while (at < list.size() && (taken[at] || !list[at].id || *list[at].id != v.id))
            ++at;
        const bool own = at < list.size();
        if (own)
            taken[at] = true;
        const auto old = index.find(v.id);
        const bool make = !own && old == index.end();
        T o = own ? list[at] : make ? T{} : *old->second;
        put(ctx, o, v, make);
        if (make)
            ++ctx.created;
        else
            kept.insert(v.id);
        out.push_back(std::move(o));
    }
    for (std::size_t i = 0; i < list.size(); ++i)
        if (!taken[i])
        {
            // The kinds Paragon does not hold whole (triggers, waypoints) are kept; the others are gone.
            if (keepOthers)
                out.push_back(list[i]);
            else
                ++ctx.removed;
        }
    list = std::move(out);
}

void PutStore(WriteCtx &ctx, sv::Store &s, const dl_sv_store &v, bool make)
{
    if (make)
    {
        s.id = ctx.Claim(v.id);
        s.templateResRef = Wide(v.template_resref);
        s.eventScript = Wide(v.event_script);
        if (v.has_max_items)
            s.maxItems = v.max_items;
    }
    Put(s.tag, Wide(v.tag), make);
    Put(s.position, V3(v.position), make);
    // The store's own values, which the engine always writes (0x007EB510): set whether the file had them or not.
    if (v.has_markup)
        s.markUp = v.markup;
    if (v.has_markdown)
        s.markDown = v.markdown;
    if (v.has_gold)
        s.gold = v.gold;
    if (v.has_max_buy_price)
        s.maxBuyPrice = v.max_buy_price;
    Assign(s.willNotBuy, v.will_not_buy, v.will_not_buy_count);
    Assign(s.willOnlyBuy, v.will_only_buy, v.will_only_buy_count);
    SyncItems(ctx, s.items, Span(v.items, v.item_count), false);
}

// The stores of an area: the engine reads no ObjectID for a store (a new one at each load), so each view is the file's
// store of this area with the same tag (else the same template), in order, with the view's fields laid over, or a new
// one. The file's stores no view names are kept (Paragon may not hold them: an area from an older save of its own).
void SyncStores(WriteCtx &ctx, std::vector<sv::Store> &list, std::span<const dl_sv_store> views)
{
    std::vector<sv::Store> out;
    std::vector<bool> taken(list.size());
    const auto find = [&](const auto &same) {
        for (std::size_t i = 0; i < list.size(); ++i)
            if (!taken[i] && same(list[i]))
                return i;
        return list.size();
    };
    for (const auto &v : views)
    {
        const std::wstring tag = Wide(v.tag), resref = Wide(v.template_resref);
        const auto tagOf = [](const sv::Store &s) { return s.tag && !s.tag->empty() ? *s.tag : s.templateResRef.value_or(L""); };
        const std::wstring want = tag.empty() ? resref : tag;
        std::size_t at = find([&](const sv::Store &s) { return SameText(tagOf(s), want); });
        if (at == list.size())
            at = find([&](const sv::Store &s) { return SameText(s.templateResRef.value_or(L""), resref); });
        const bool make = at == list.size();
        sv::Store s = make ? sv::Store{} : list[at];
        if (!make)
            taken[at] = true;
        PutStore(ctx, s, v, make);
        if (make)
            ++ctx.created;
        out.push_back(std::move(s));
    }
    for (std::size_t i = 0; i < list.size(); ++i)
        if (!taken[i])
            out.push_back(list[i]);
    list = std::move(out);
}

void PutArea(WriteCtx &ctx, sv::Area &a, const dl_sv_area &v)
{
    SyncObjects(ctx, a.placeables, Span(v.placeables, v.placeable_count), ctx.placeables, PutPlaceable);
    // A model that holds the area whole (every list, as the engine's writer 0x00683C80 writes them) gives each list as it is:
    // a file's object it lacks was destroyed (the load makes only the save's: CCArea::ReadTriggerList 0x00687AC0,
    // ReadWaypointList 0x0067DE40, ReadAreaEffectList 0x0067E0D0), and is dropped. Each object is the file's of its id where
    // the file has it (a model read from this file: an unchanged rewrite is the same bytes), else made from the model: a
    // trigger the game loaded takes a fresh id (the load reads no ObjectID for one), and is made, its fields every one the load
    // reads (a trap's and a transition's own are written and never read). An older model's keeps the file's triggers,
    // waypoints and areas of effect it lacks.
    const bool keep = v.whole == 0;
    SyncObjects(ctx, a.triggers, Span(v.triggers, v.trigger_count), ctx.triggers, PutTrigger, keep);
    if (v.whole)
    {
        const std::unordered_map<uint32_t, const sv::AreaOfEffect *> none;
        SyncObjects(ctx, a.aoes, Span(v.aoes, v.aoe_count), none, PutAoe);
    }
    SyncObjects(ctx, a.waypoints, Span(v.waypoints, v.waypoint_count), ctx.waypoints, PutWaypoint, keep);
    SyncObjects(ctx, a.creatures, Span(v.creatures, v.creature_count), ctx.creatures,
                [](WriteCtx &c, sv::Creature &o, const dl_sv_creature &view, bool make) {
                    if (make)
                        o.kind = sv::Creature::Kind::Area;
                    PutCreature(c, o, view, make);
                });
    SyncStores(ctx, a.stores, Span(v.stores, v.store_count));
    if (v.room_viewed_count)
        Assign(a.roomsViewed, v.rooms_viewed, v.room_viewed_count);
    SyncEffects(a.effects, Span(v.effects, v.effect_count), ctx);
    SyncVars(a.variables, Span(v.vars, v.var_count), true);
    // The area's sound objects (SavegameAreaSounds): the views are the area's whole list; an older model's holding none
    // leaves the file's, a whole one's holding none has none (ReadSoundList 0x0067DA40 takes the save's list, an empty one too).
    if (v.sound_count || v.whole)
        SyncSounds(ctx, a.sounds, Span(v.sounds, v.sound_count));
    // An area the file has keeps its grid's size (the load takes bytes of exactly W * H / 8 + 1 and ignores others); a new
    // one takes the model's, which is made at that size from the same rectangle.
    if (v.explored_size && (a.map.bits.empty() || v.explored_size == a.map.bits.size()))
        Assign(a.map.bits, v.explored, v.explored_size);
    // AreaMinImportance (16020) is the area's +0x23C, which CCArea::WriteToSave writes (0x00684092).
    if (v.has_min_creature_importance)
        a.minCreatureImportance = v.min_creature_importance;
}

// The journal's three lists (active, completed, the orphans) from their views: each entry the file's quest of its resref
// or, where the file has none left for it, a new one. A file's quest stands for one entry only: a list may hold one resref
// twice (`Journal::WriteToSave` 0x006EE250 writes each entry it has; an original's orphans hold lot100pt_bandits2_sub twice,
// with two texts), and each entry keeps its own struct. An entry takes the same list's quest first, then another list's (a
// quest finished since the file was saved); within each, one whose title and text are the entry's before one of its resref
// alone, and in the list's order.
void PutQuests(std::array<std::vector<sv::Quest> *, 3> lists, std::array<std::span<const dl_sv_quest>, 3> views)
{
    std::vector<sv::Quest> all;
    std::array<size_t, 4> begin{};
    for (size_t l = 0; l < lists.size(); ++l)
    {
        begin[l] = all.size();
        all.insert(all.end(), lists[l]->begin(), lists[l]->end());
    }
    begin[3] = all.size();
    std::vector<bool> taken(all.size(), false);
    constexpr size_t kNone = static_cast<size_t>(-1);
    std::array<std::vector<size_t>, 3> found;
    for (size_t l = 0; l < lists.size(); ++l)
        found[l].assign(views[l].size(), kNone);
    const auto take = [&](const dl_sv_quest &v, size_t from, size_t to, bool strings) {
        const std::wstring resref = Wide(v.resref);
        const uint32_t title = v.has_title ? v.title : sv::kNoStrref;
        const uint32_t text = v.has_text ? v.text : sv::kNoStrref;
        for (size_t i = from; i < to; ++i)
            if (!taken[i] && SameText(all[i].resRef, resref) &&
                (!strings || (all[i].titleStrref == title && all[i].textStrref == text)))
            {
                taken[i] = true;
                return i;
            }
        return kNone;
    };
    for (const bool own : {true, false})
        for (const bool strings : {true, false})
            for (size_t l = 0; l < lists.size(); ++l)
                for (size_t e = 0; e < views[l].size(); ++e)
                    if (found[l][e] == kNone)
                        found[l][e] = own ? take(views[l][e], begin[l], begin[l + 1], strings)
                                          : take(views[l][e], 0, all.size(), strings);
    for (size_t l = 0; l < lists.size(); ++l)
    {
        std::vector<sv::Quest> out;
        for (size_t e = 0; e < views[l].size(); ++e)
        {
            const auto &v = views[l][e];
            sv::Quest q;
            if (found[l][e] != kNone)
                q = all[found[l][e]];
            else
            {
                q.resRef = Wide(v.resref);
                q.parentPlot = Wide(v.parent);
                q.group = Wide(v.group);
                q.titleStrref = v.has_title ? v.title : sv::kNoStrref;
                q.textStrref = v.has_text ? v.text : sv::kNoStrref;
            }
            q.completed = v.completed;
            // The file keeps 255 for a finished entry's flag, which only a changed truth value replaces.
            if ((q.updated != 0) != (v.updated != 0))
                q.updated = v.updated;
            if (v.area_tag && *v.area_tag)
                q.areaTag = Wide(v.area_tag);
            if (v.offer_id && *v.offer_id)
                q.offerId = Wide(v.offer_id);
            out.push_back(std::move(q));
        }
        *lists[l] = std::move(out);
    }
}

void PutCampaign(sv::Campaign &c, const dl_sv_campaign &v)
{
    SyncVars(c.variables, Span(v.vars, v.var_count), true);
    if (v.entry_area && *v.entry_area)
    {
        c.entryArea = Wide(v.entry_area);
        if (v.entry_area_list && *v.entry_area_list)
            c.entryAreaList = Wide(v.entry_area_list);
        c.entryPosition = V3(v.entry_position);
        c.entryOrientation = V3(v.entry_orientation);
    }
    c.creatureTimeBeforeDecay = v.creature_time_before_decay;
    for (const auto &g : Span(v.groups, v.group_count))
    {
        auto at = std::find_if(c.groups.begin(), c.groups.end(),
                               [&](const auto &x) { return x.id == static_cast<uint32_t>(g.id); });
        if (at == c.groups.end())
        {
            if (g.hostile_count == 0)
                continue;
            sv::Group made;
            made.id = static_cast<uint32_t>(g.id);
            c.groups.push_back(std::move(made));
            at = c.groups.end() - 1;
        }
        Assign(at->hostiles, g.hostiles, g.hostile_count);
    }
    PutQuests({&c.journal.active, &c.journal.completed, &c.journal.orphans},
              {Span(v.active, v.active_count), Span(v.completed, v.completed_count), Span(v.bare, v.bare_count)});
    c.journal.activeResRef = Wide(v.journal_marked);
    // The story text (0x407F) as Journal::WriteToSave writes it (0x006EE250): the current one's string id. A changed id drops the
    // text the file kept for the old one; the same id keeps it.
    if (c.journal.storyTextStrref != v.journal_story_text)
    {
        c.journal.storyTextStrref = v.journal_story_text;
        c.journal.storyText.clear();
    }
    // Every group of the journal's PlotGroups in the given order (the GROU list, 0x408D: the loop at 0x006EE182), each keeping where
    // a read found the one of its name (for the writer's order).
    {
        std::vector<sv::JournalGroup> groups;
        for (const auto &g : Span(v.journal_groups, v.journal_group_count))
        {
            const std::wstring resref = Wide(g.resref);
            const auto old = std::find_if(c.journal.groups.begin(), c.journal.groups.end(),
                                          [&](const sv::JournalGroup &x) { return SameText(x.resRef, resref); });
            sv::JournalGroup made;
            if (old != c.journal.groups.end())
                made = *old;
            else
                made.resRef = resref;
            made.priority = g.priority;
            made.openInCurrent = g.open_in_current;
            made.openInCompleted = g.open_in_completed;
            groups.push_back(std::move(made));
        }
        c.journal.groups = std::move(groups);
    }
    for (const auto &d : Span(v.destinations, v.destination_count))
    {
        const std::wstring tag = Wide(d.tag);
        auto at = std::find_if(c.journal.plotDestinations.begin(), c.journal.plotDestinations.end(),
                               [&](const auto &x) { return SameText(x.tag, tag); });
        if (at == c.journal.plotDestinations.end())
        {
            sv::PlotDestination made;
            made.tag = tag;
            c.journal.plotDestinations.push_back(std::move(made));
            at = c.journal.plotDestinations.end() - 1;
        }
        at->guids.clear();
        for (const auto g : Span(d.guids, d.guid_count))
            at->guids.push_back(Wide(g));
    }
    c.journal.conversations.clear();
    for (const auto &conv : Span(v.conversations, v.conversation_count))
    {
        auto &lines = c.journal.conversations.emplace_back();
        for (const auto &l : Span(conv.lines, conv.line_count))
            lines.push_back({l.speaker, l.text, l.reply});
    }
    // The barks in the order given, each keeping where a read found the one in its place (for the writer's order).
    std::vector<sv::AmbientDialog> ambient;
    for (const auto &d : Span(v.ambient, v.ambient_count))
    {
        sv::AmbientDialog one = ambient.size() < c.ambientDialogs.size() ? c.ambientDialogs[ambient.size()] : sv::AmbientDialog{};
        one.owner = d.owner;
        one.speaker = d.speaker;
        one.resRef = Wide(d.conversation);
        one.line = d.line;
        ambient.push_back(std::move(one));
    }
    c.ambientDialogs = std::move(ambient);
    for (const auto &p : Span(v.plot_actions, v.plot_action_count))
    {
        auto at = std::find_if(c.plotActions.list.begin(), c.plotActions.list.end(),
                               [&](const auto &x) { return x.id == p.id; });
        if (at == c.plotActions.list.end())
        {
            c.plotActions.list.push_back({});
            at = c.plotActions.list.end() - 1;
            at->id = static_cast<uint16_t>(p.id);
        }
        at->state = static_cast<uint16_t>(p.state);
        at->count = p.count;
        at->updated = static_cast<int8_t>(p.updated);
    }
    c.plotActions.enabled = v.plot_actions_enabled;
    c.plotActions.currentSet = static_cast<std::uint16_t>(v.plot_actions_set);
    if (v.world_map && *v.world_map)
        c.worldMap.primaryMap = Wide(v.world_map);
    if (v.world_map_secondary)
        c.worldMap.secondaryMap = Wide(v.world_map_secondary);
    c.worldMap.guiStatus = static_cast<uint32_t>(v.world_map_gui);
    // The last pin clicked (WorldMap::WriteToSave 0x00700FE0 writes +0xB8 as 0x4197).
    c.worldMap.lastPinClicked = v.world_map_last_pin;
    // A map or a pin the file lacks is made only for a file with no maps (a blank's): an original's lists every one it has.
    const bool fresh_maps = c.worldMap.maps.empty();
    for (const auto &p : Span(v.pins, v.pin_count))
    {
        const std::wstring map = Wide(p.map), tag = Wide(p.tag);
        // A map or a pin the file lacks (a blank's has none) is made with its tag; the engine takes a saved one by its tag
        // among the world maps it made from the .map resources (SAVES.md; the lookup by tag is read, the ids are not).
        auto map_at = std::find_if(c.worldMap.maps.begin(), c.worldMap.maps.end(),
                                   [&](const auto &m) { return SameText(m.tag, map); });
        if (map_at == c.worldMap.maps.end())
        {
            if (!fresh_maps)
                continue;
            sv::WorldMapMap made;
            made.tag = map;
            c.worldMap.maps.push_back(std::move(made));
            map_at = c.worldMap.maps.end() - 1;
        }
        auto &m = *map_at;
        auto pin_at = std::find_if(m.pins.begin(), m.pins.end(), [&](const auto &x) { return SameText(x.tag, tag); });
        if (pin_at == m.pins.end())
        {
            if (!fresh_maps)
                continue;
            sv::WorldMapPin made;
            made.tag = tag;
            m.pins.push_back(std::move(made));
            pin_at = m.pins.end() - 1;
        }
        pin_at->state = static_cast<int8_t>(p.state);
        pin_at->activatedPreviously = p.activated != 0 ? 1 : 0;
        // The pin's LastState (+0x98), field 16793 (0x4199): MapLocation::SaveToStruct 0x007F6B60 writes it (0x007F6BF7).
        pin_at->lastState = static_cast<int8_t>(p.last_state);
    }
    // Each map's player pin and route, by its tag (MapObject's saver 0x007C61B0 writes them from the map's +0x16C, +0xFC and
    // +0x118).
    for (const auto &w : Span(v.maps, v.map_count))
    {
        const std::wstring tag = Wide(w.tag);
        const auto points = [](const dl_sv_point *at, uint32_t count) {
            std::vector<std::pair<float, float>> out;
            for (const auto &p : Span(at, count))
                out.emplace_back(p.x, p.y);
            return out;
        };
        if (fresh_maps &&
            std::none_of(c.worldMap.maps.begin(), c.worldMap.maps.end(), [&](const auto &m) { return SameText(m.tag, tag); }))
        {
            sv::WorldMapMap made;
            made.tag = tag;
            c.worldMap.maps.push_back(std::move(made));
        }
        // A map the file lacks but whose route Paragon holds is made too: the load clears a matched map's two lists and
        // rebuilds them from the save (MapObject::LoadFromSave 0x007C7DD0), so a map left out, or written with empty
        // lists, loses its points.
        if (!fresh_maps && (w.before_count || w.after_count) &&
            std::none_of(c.worldMap.maps.begin(), c.worldMap.maps.end(), [&](const auto &m) { return SameText(m.tag, tag); }))
        {
            sv::WorldMapMap made;
            made.tag = tag;
            c.worldMap.maps.push_back(std::move(made));
        }
        for (auto &m : c.worldMap.maps)
            if (SameText(m.tag, tag))
            {
                m.playerLocation = Wide(w.player ? w.player : "");
                m.travelPathBefore = points(w.before, w.before_count);
                m.travelPathAfter = points(w.after, w.after_count);
            }
    }
}

void PutParty(WriteCtx &ctx, sv::Party &p, const dl_sv_party &v)
{
    SyncObjects(ctx, p.pool, Span(v.pool, v.pool_count), ctx.creatures,
                [](WriteCtx &c, sv::Creature &o, const dl_sv_creature &view, bool make) {
                    if (make)
                        o.kind = sv::Creature::Kind::Pool;
                    PutCreature(c, o, view, make);
                });
    SyncItems(ctx, p.backpack, Span(v.backpack, v.backpack_count), false, false);
    SyncItems(ctx, p.plotItems, Span(v.plot_items, v.plot_item_count), false, false);
    Put(p.money, v.money, false);
    Put(p.maxItems, v.max_items, false);
    if (v.recipe_count)
    {
        std::vector<int32_t> recipes;
        Assign(recipes, v.recipes, v.recipe_count);
        p.craftingRecipes = std::move(recipes);
    }
    if (v.selected)
        p.selectedCharacter = v.selected;
    Put(p.leader, v.leader, v.leader != 0);
    {
        // The approval list is the world's: each record as given, a saved one's source kept.
        std::vector<sv::Approval> approvals;
        for (const auto &a : Span(v.approvals, v.approval_count))
        {
            const auto at = std::find_if(p.approvals.begin(), p.approvals.end(),
                                         [&](const auto &x) { return x.id == static_cast<uint32_t>(a.id); });
            sv::Approval r = at != p.approvals.end() ? *at : sv::Approval{};
            r.id = static_cast<uint32_t>(a.id);
            r.level = a.level;
            if (r.descStrref != a.desc_strref)
                r.descText.clear();
            r.descStrref = a.desc_strref;
            approvals.push_back(std::move(r));
        }
        p.approvals = std::move(approvals);
    }
    // The party's flags, each where the file has its field, as CCParty::WriteToSave (0x006343A0) writes them (HasField
    // first), and the backpack's sort always (16299, written unconditionally there).
    Put(p.autoLevelDefault, v.auto_level_default, false);
    Put(p.quickbarLocked, v.quickbar_locked, false);
    Put(p.holdPositions, v.hold_positions, false);
    Put(p.runInDriveMode, v.run_in_drive_mode, false);
    Put(p.qbarExpansion, v.quickbar_expand, false);
    Put(p.backpackSort, static_cast<uint8_t>(v.backpack_sort), true);
    p.pickerGuiStatus = static_cast<std::uint32_t>(v.picker_gui_status);
    {
        // The stored items (16288) and the newly acquired ones (16290) are the world's: as given, a file's element kept by
        // place for its source.
        std::vector<sv::StoredItem> stored;
        for (const auto &s : Span(v.stored_items, v.stored_item_count))
        {
            sv::StoredItem r;
            r.source = stored.size() < p.itemStorage.size() ? p.itemStorage[stored.size()].source : sv::kNoSource;
            r.item = s.item;
            r.owner = s.owner;
            r.slot = s.slot;
            r.weaponSet = s.weapon_set;
            stored.push_back(r);
        }
        p.itemStorage = std::move(stored);
        p.newItems.assign(v.new_items, v.new_items + v.new_item_count);
    }
    // The plot manager's list is the model's, every plot in its order (PlotManager::WriteToSave 0x0075CE00 writes the whole
    // list from its head): each entry keeps the file's source where it had the plot, and one the file lacked is made; a plot
    // of the file's that the model lacks is not written.
    {
        std::vector<sv::PlotEntry> plots;
        for (const auto &e : Span(v.plots, v.plot_count))
        {
            const std::wstring guid = Wide(e.guid);
            const auto at = std::find_if(p.plots.begin(), p.plots.end(), [&](const auto &x) { return SameText(x.guid, guid); });
            sv::PlotEntry entry;
            if (at != p.plots.end())
            {
                entry = *at;
            }
            else
            {
                // A GUID is written as the engine writes one, in capitals.
                entry.guid = guid;
                for (auto &c : entry.guid)
                    c = static_cast<wchar_t>(std::towupper(c));
            }
            entry.flags = {e.words[0], e.words[1], e.words[2], e.words[3]};
            plots.push_back(std::move(entry));
        }
        p.plots = std::move(plots);
    }
    // The journal's unread codex entries are the world's: as given.
    p.unreadCodex.clear();
    for (const auto *g : Span(v.unread_codex, v.unread_codex_count))
        p.unreadCodex.push_back(Wide(g));
    std::unordered_set<uint32_t> seen(p.seenLines.begin(), p.seenLines.end());
    for (const auto line : Span(v.seen_lines, v.seen_line_count))
        if (seen.insert(line).second)
            p.seenLines.push_back(line);
}

// The events: the queue is the views' (Paragon's world queue, one source of truth). Each is built with core's makers,
// a plain event from its five members and a script event with its payload (one without is dropped by the engine, so a
// view with a script id and no payload is left out); the file's events the views lack are removed from the queue.
void PutEvents(WriteCtx &ctx, sv::GameState &state, std::span<const dl_sv_event> views)
{
    std::vector<sv::QueuedEvent> out;
    std::vector<bool> taken(state.eventQueue.size());
    // The file's own event that is the same one (an unchanged event stays as the file has it, resources and all).
    const auto same = [](const sv::QueuedEvent &o, const sv::QueuedEvent &e) {
        if (o.id != e.id || o.day != e.day || o.time != e.time || o.caller != e.caller || o.target != e.target ||
            o.script.has_value() != e.script.has_value())
            return false;
        if (!o.script)
            return true;
        const auto &a = *o.script;
        const auto &b = *e.script;
        return a.type == b.type && a.creator == b.creator && a.target == b.target && a.scriptName == b.scriptName &&
               a.data.ints == b.data.ints && a.data.floats == b.data.floats && a.data.bools == b.data.bools &&
               a.data.objects == b.data.objects && a.data.strings == b.data.strings &&
               a.data.vectors.size() == b.data.vectors.size() && a.data.quaternions.size() == b.data.quaternions.size();
    };
    for (const auto &v : views)
    {
        const auto id = static_cast<uint32_t>(v.id);
        const auto day = static_cast<uint32_t>(v.day);
        const auto time = static_cast<uint32_t>(v.time);
        sv::QueuedEvent made;
        if (v.has_script)
        {
            sv::ScriptEvent payload;
            payload.type = v.script_type;
            payload.creator = v.script_creator;
            payload.target = v.script_target;
            payload.scriptName = Wide(v.script_name);
            PutData(payload.data, v.script_data);
            made = sv::QueuedEvent::MakeScript(id, day, time, v.caller, v.target, std::move(payload));
        }
        else if (id == 10 || id == 24)
        {
            ctx.notes.push_back("a script event (" + std::to_string(id) + ") with no payload is left out");
            continue;
        }
        else
            made = sv::QueuedEvent::MakePlain(id, day, time, v.caller, v.target);
        std::size_t at = 0;
        while (at < state.eventQueue.size() && (taken[at] || !same(state.eventQueue[at], made)))
            ++at;
        if (at < state.eventQueue.size())
        {
            taken[at] = true;
            out.push_back(state.eventQueue[at]);
        }
        else
            out.push_back(std::move(made));
    }
    // The engine's own events, which Paragon's world has no counterpart of (a load restores only script events), stay as the
    // file has them. [I]
    for (std::size_t i = 0; i < state.eventQueue.size(); ++i)
        if (!taken[i] && !state.eventQueue[i].script)
            out.push_back(state.eventQueue[i]);
    ctx.notes.push_back("event queue: " + std::to_string(out.size()) + " written (" +
                        std::to_string(state.eventQueue.size()) + " in the original)");
    state.eventQueue = std::move(out);
}

} // namespace

struct dl_save_written
{
    std::vector<std::byte> bytes;
    std::string report;
    std::vector<uint32_t> duplicates;
    uint32_t created = 0, removed = 0, renumbered = 0, unwritten = 0;
};

extern "C"
{

    dl_save_written *dl_save_write(const uint8_t *original, size_t len, const dl_sv_top *top, const dl_sv_area *areas,
                                   uint32_t area_count)
    {
        return Guard([&]() -> dl_save_written * {
            const auto bytes = Copied(original, len);
            auto read = sv::Read(bytes);
            // A blank save has no hero: the model's is made.
            const bool fresh = read && !read->hero && read->areas.empty();
            if (!read || (!read->hero && !fresh))
            {
                Fail("the original is not a saved game with a hero");
                return nullptr;
            }
            WriteCtx ctx;
            ctx.before = *read;
            ctx.fresh = fresh;
            ctx.Collect();
            if (const auto dups = read->DuplicateIds(); !dups.empty())
                ctx.notes.push_back("the original holds " + std::to_string(dups.size()) + " object ids more than once");
            auto &save = *read;
            if (fresh)
            {
                // A save from core's Blank: what the engine's own fresh structs hold that the blank's do not (the
                // campaign's module id and resource, the id pools as a save has them; the build is the blank's).
                save.hero.emplace();
                save.hero->kind = sv::Creature::Kind::Hero;
                save.campaign.id = 1;
                save.campaign.resource = L"single player";
                save.idPools = {{1, 0x3FFFFFFFu}, {0, 0}, {2, 0x7FFFFFFFu}};
            }
            // The PartyList is written where the model has a party and left out where it has none.
            if (top->has_party && !save.party)
                save.party.emplace();
            else if (!top->has_party)
                save.party.reset();
            if (fresh && save.party)
                save.party->id = ctx.Claim(top->party.id);
            PutCampaign(save.campaign, top->campaign);
            ctx.module = save.campaign.resource;
            PutCreature(ctx, *save.hero, top->hero, fresh);
            if (save.party)
                PutParty(ctx, *save.party, top->party);
            save.timePlayedSeconds = top->seconds_played;
            save.mapZoom = top->map_zoom;
            save.mapLegend = top->map_legend;
            // VERS's cheat byte (16007), which SetCheatUsedFlag (0x00643570) sets to 1 and nothing clears: the model carries
            // it from the save loaded (or from the flag) and the file takes the model's.
            save.version.cheatUsed = top->cheat_used != 0 ? 1 : 0;
            save.state.worldDay = top->world_day;
            save.state.worldTimeMs = top->world_time;
            PutEvents(ctx, save.state,Span(top->events, top->event_count));
            for (const auto &view : Span(areas, area_count))
            {
                const std::wstring tag = Wide(view.tag);
                auto at = std::find_if(save.areas.begin(), save.areas.end(),
                                             [&](const auto &a) { return SameText(a.tag, tag); });
                if (at == save.areas.end())
                {
                    // An area the file holds no struct for (every area of a blank; one the game entered since the file
                    // was saved, a travel to a list it never held, #542): `CSAreaList::PrepareSaveStructs` (0x006FB3A0)
                    // grows the area list (0x006FB817) by a fresh ARE1 for each loaded area without one, after the
                    // structs it keeps, sets its Tag (0x006FB985), and `CCArea::WriteToSave` (0x00683C80) fills it. The
                    // file's other areas keep their places and bytes.
                    sv::Area made;
                    made.tag = tag;
                    made.id = ctx.Claim(view.id);
                    // Every area of a real save holds 1 (124 of 124); the engine's source (area +0x23C) is not read.
                    made.minCreatureImportance = 1;
                    save.areas.push_back(std::move(made));
                    at = save.areas.end() - 1;
                }
                PutArea(ctx, *at, view);
            }
            save.state.effectStartingId = std::max(save.state.effectStartingId, ctx.lastEffect);
            for (auto &pool : save.idPools)
                if (pool.group == 0)
                    pool.lastId = std::max(pool.lastId, ctx.claimedMax);
            auto written = sv::Write(bytes, save);
            if (!written)
            {
                Fail("core could not write the save");
                return nullptr;
            }
            auto out = std::make_unique<dl_save_written>();
            out->bytes = std::move(written->bytes);
            out->duplicates = std::move(written->duplicateIds);
            out->created = ctx.created;
            out->removed = ctx.removed;
            out->renumbered = ctx.renumbered;
            for (const auto &u : written->unwritten)
            {
                out->unwritten += static_cast<uint32_t>(u.count);
                out->report += u.structLabel + " " + std::to_string(u.field) + ": " + u.reason + " (" +
                               std::to_string(u.count) + ")\n";
            }
            for (const auto &n : ctx.notes)
                out->report += n + "\n";
            return out.release();
        });
    }

    const uint8_t *dl_save_written_bytes(const dl_save_written *w, size_t *len)
    {
        *len = w->bytes.size();
        return reinterpret_cast<const uint8_t *>(w->bytes.data());
    }

    const char *dl_save_written_report(const dl_save_written *w)
    {
        return w->report.c_str();
    }

    const uint32_t *dl_save_written_duplicates(const dl_save_written *w, uint32_t *count)
    {
        *count = static_cast<uint32_t>(w->duplicates.size());
        return w->duplicates.data();
    }

    void dl_save_written_counts(const dl_save_written *w, uint32_t *created, uint32_t *removed, uint32_t *renumbered,
                                uint32_t *unwritten)
    {
        *created = w->created;
        *removed = w->removed;
        *renumbered = w->renumbered;
        *unwritten = w->unwritten;
    }

    void dl_save_written_free(dl_save_written *w)
    {
        delete w;
    }

    // A save with nothing in it (core's savegame::Blank), to give dl_save_write as the original.
    dl_save_written *dl_save_blank(void)
    {
        return Guard([&]() -> dl_save_written * {
            auto out = std::make_unique<dl_save_written>();
            out->bytes = core::savegame::Blank();
            if (out->bytes.empty())
            {
                Fail("core made no blank save");
                return nullptr;
            }
            return out.release();
        });
    }

    // The metadata of a save written: the original's .met with what the load screen shows set.
    dl_save_written *dl_save_meta_write(const uint8_t *original, size_t len, const dl_save_meta *meta)
    {
        return Guard([&]() -> dl_save_written * {
            // No original: core's blank metadata, every field the load list shows set.
            const auto bytes = len ? Copied(original, len) : core::SaveMeta::Blank();
            auto parsed = core::SaveMeta::Parse(bytes);
            if (!parsed)
            {
                Fail("not a save's metadata");
                return nullptr;
            }
            // The story and the file's other fields ride along (core's Write).
            parsed->secondsPlayed = meta->seconds_played;
            parsed->level = meta->level;
            parsed->area = Wide(meta->area);
            parsed->name = Wide(meta->name);
            parsed->character = Wide(meta->character);
            parsed->characterClass = meta->character_class;
            parsed->gender = meta->gender;
            parsed->race = meta->race;
            parsed->background = meta->background;
            // The module lists (WriteMetadata 0x00648110, 0x41A9 and 0x41AA together): given when the module list is not
            // empty, else the file's ride along.
            if (meta->modules && meta->modules[0])
            {
                parsed->modules = Wide(meta->modules);
                parsed->moduleOverrides = Wide(meta->module_overrides);
            }
            auto written = core::SaveMeta::Write(bytes, *parsed);
            if (!written)
            {
                Fail("core could not write the save's metadata");
                return nullptr;
            }
            auto out = std::make_unique<dl_save_written>();
            out->bytes = std::move(written->bytes);
            out->unwritten = static_cast<uint32_t>(written->unwritten.size());
            for (const auto label : written->unwritten)
                out->report += "metadata field " + std::to_string(label) + " is not in the file\n";
            return out.release();
        });
    }

} // extern "C"
