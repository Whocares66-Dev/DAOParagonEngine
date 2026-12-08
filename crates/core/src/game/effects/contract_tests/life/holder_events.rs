//! Apply and remove events on an effect's holder.

use super::*;

/// When a script applies an effect of a scripted type, the effects manager shall run the holder's APPLY_EFFECT before
/// the command returns, with the effect as its effect and the effect not yet listed. [`RaiseApplyEffect` 0x0079FE90;
/// `EffectsManager::AddEffect` 0x007A1920: `ApplyEffect` at 0x007A19DD, `EffectList::AddEffect` at 0x007A19FA]
#[test]
fn a_scripted_type_runs_apply_effect_before_it_is_listed() {
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(TYPE_DAMAGE, false)],
        "listed once the command returned"
    );
    let id = list_of(&w, c)[0].id;
    // The event's type; the event's effect's type, integer 0 and id; GetHasEffects on the holder during the event.
    assert_eq!(log, [APPLY_EFFECT, "1013", "42", id.to_string().as_str(), "0"]);
    let log = apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_INSTANT, 0.0);
    assert_eq!(
        log,
        [APPLY_EFFECT, "1013", "42", (id + 1).to_string().as_str(), "1"],
        "an instant one alike, the earlier one seen listed"
    );
}

/// When an effect of an engine type other than 7 is applied, the effects manager shall never run the holder's
/// APPLY_EFFECT for it. [`EffectsManager::InitHandlerTables` 0x007A1820; `ApplyEffect` 0x007A0E30 answering its
/// handler's result]
#[test]
fn the_engines_types_raise_no_apply_effect() {
    for kind in [1, 2, 4, 5, 6, 8, 9, 10, 11] {
        let (mut w, c) = holder("keeper");
        let log = apply_kind(&mut w, None, c, kind, DURATION_TEMPORARY, 5.0);
        assert!(log.is_empty(), "type {kind}: {log:?}");
        assert_eq!(list_of(&w, c).len(), 1, "type {kind} is listed");
    }
}

/// When a death effect (7) is applied, the effects manager shall immediately run APPLY_EFFECT on the holder's script.
/// [`ApplyDeathEffectHandler` 0x007A12E0 stored at 0x007A18BC]
#[test]
fn the_deaths_apply_handler_runs_apply_effect() {
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"], "applied by a script");
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    let log = hand(&mut w, None, c, held(TYPE_DEATH, DURATION_PERMANENT, 0, c, 1));
    assert_eq!(log.first().map(String::as_str), Some(APPLY_EFFECT), "handed: {log:?}");
}

/// When a death effect (7) is removed, the effects manager shall immediately run REMOVE_EFFECT on the holder's script.
/// [`RemoveDeathEffectHandler` 0x007A1410 stored at 0x007A18C6]
#[test]
fn the_deaths_remove_handler_runs_remove_effect() {
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    w.effects_mut(c)
        .unwrap()
        .push(held(TYPE_DEATH, DURATION_DEATH, 0, c, 1));
    let log = removed(&mut w, c, 1);
    assert_eq!(
        log.first().map(String::as_str),
        Some(REMOVE_EFFECT_EVENT),
        "removed: {log:?}"
    );
}

/// When the holder's event script runs for an effect, the effects holder shall run the script of the object the holder
/// is, not the effect creator's. [the holder's slot 10, `CCObject::RunEventScript` adjustor 0x0069A130 into 0x00698960]
#[test]
fn the_event_runs_on_the_holders_script_not_the_creators() {
    let (mut w, area) = world();
    let creator = creature(&mut w, area, 0, Vec3::ZERO);
    w.script_state_mut(creator).unwrap().script = "rejecter".into();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.script_state_mut(c).unwrap().script = "keeper".into();
    let log = apply_by(&mut w, None, creator, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(TYPE_DAMAGE, false)],
        "the creator's script did not run"
    );
    let id = list_of(&w, c)[0].id.to_string();
    assert_eq!(log, [APPLY_EFFECT, "1013", "42", id.as_str(), "0"]);
    assert_eq!(remove_kind(&mut w, c, TYPE_DAMAGE)[0], REMOVE_EFFECT_EVENT);
}

/// When APPLY_EFFECT or REMOVE_EFFECT runs, the effects manager shall immediately give the event no creator:
/// GetEventCreator answers OBJECT_INVALID, whoever made the effect. [the plain `CScriptEvent` constructor 0x0069BAC0
/// from `RaiseApplyEffect` 0x0079FE90 and `RaiseRemoveEffect` 0x007A0840]
#[test]
fn the_apply_and_remove_events_carry_no_creator() {
    // PrintObject(GetEventCreator(GetCurrentEvent()), 0)
    let prints_creator = Script::assemble(
        "holder",
        vec![
            Op::Const(I(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_CREATOR,
                args: 1,
            },
            Op::Action {
                command: PRINT_OBJECT,
                args: 2,
            },
            Op::Retn,
        ],
    );
    let mut scripts = Always(Arc::new(prints_creator));
    let (mut w, area) = world();
    let creator = creature(&mut w, area, 0, Vec3::ZERO);
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.script_state_mut(c).unwrap().script = "holder".into();
    let e = made(&mut w, None, creator, TYPE_DAMAGE);
    let args = [I(DURATION_PERMANENT), e, O(c), F(0.0), O(creator), I(0)];
    let (_, applied) = cmd_with(
        &mut w,
        None,
        creator,
        ENGINE_APPLY_EFFECT_ON_OBJECT,
        &args,
        &mut scripts,
    );
    assert_eq!(applied, [format!("{OBJECT_INVALID:x}")], "APPLY_EFFECT");
    let args = [O(c), I(TYPE_DAMAGE), I(0), O(OBJECT_INVALID)];
    let (_, removed) = cmd_with(&mut w, None, creator, REMOVE_EFFECTS_BY_PARAMETERS, &args, &mut scripts);
    assert_eq!(removed, [format!("{OBJECT_INVALID:x}")], "REMOVE_EFFECT");
}
