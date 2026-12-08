use super::{NamedSampler, SAMPLER_STAGES, SAMPLER_TYPES, SamplerEntry, State, Values};

fn place(values: &mut Values, entry: &SamplerEntry, unit: i32) {
    if unit >= 0 && (unit as usize) < SAMPLER_STAGES {
        values.sampler[unit as usize][entry.sampler_type as usize] = Some(entry.value);
    }
}

/// Returns a state's own entries as values, a later entry of the same state replacing an earlier. A texture-named
/// sampler is placed by `units`, and left out where that gives `None` or a unit outside `0..SAMPLER_STAGES`.
pub fn values_of(state: &State, units: impl Fn(&str) -> Option<i32>) -> Values {
    let mut values = Values::default();
    for entry in &state.device {
        values.device[entry.state as usize] = Some(entry.value);
    }
    for entry in &state.samplers {
        if entry.texture.is_empty() {
            place(&mut values, entry, entry.stage);
        } else if let Some(unit) = units(&entry.texture) {
            place(&mut values, entry, unit);
        }
    }
    values
}

/// Returns a state's samplers named by a texture, in the order first named, a later entry of the same name and type
/// replacing an earlier. Names are matched with case.
pub fn named_samplers(state: &State) -> Vec<NamedSampler> {
    let mut named: Vec<NamedSampler> = Vec::new();
    for entry in &state.samplers {
        if entry.texture.is_empty() {
            continue;
        }
        let slot = if let Some(existing) = named.iter_mut().find(|n| n.texture == entry.texture) {
            existing
        } else {
            named.push(NamedSampler {
                texture: entry.texture.clone(),
                values: [None; SAMPLER_TYPES],
            });
            named.last_mut().expect("just pushed")
        };
        slot.values[entry.sampler_type as usize] = Some(entry.value);
    }
    named
}

/// Returns what is set when a pass draws under its state: the defaults, with the entries the pass names over them.
/// Nothing of the state drawn before is kept, so a value an earlier state named and this one does not is back at the
/// default. The defaults' own texture-named samplers are not part of them.
pub fn effective(defaults: &State, pass: &State, units: impl Fn(&str) -> Option<i32>) -> Values {
    let mut values = values_of(defaults, |_| None);
    let named = values_of(pass, units);
    for (dst, src) in values.device.iter_mut().zip(named.device) {
        if src.is_some() {
            *dst = src;
        }
    }
    for (dst_stage, src_stage) in values.sampler.iter_mut().zip(named.sampler) {
        for (dst, src) in dst_stage.iter_mut().zip(src_stage) {
            if src.is_some() {
                *dst = src;
            }
        }
    }
    values
}
