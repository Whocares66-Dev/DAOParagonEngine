//! How a model node finds the physics actor that follows it (`Physics::PhysicsObject::FindActorByLooseName`, 0x008398F0,
//! which `AttachPhysicsActors` calls with the node's own name, `ObjectNode` +0x64, as it is, no case folded).

/// Whether the actor named `actor` answers to the node named `wanted` (0x008398F0): the names have the same length, which is
/// not 0 (0x00839955, 0x0083995D), and agree character by character, as 16-bit characters and so case-sensitively
/// (0x008399B1, 0x008399B4). A mismatch at a place that is not the last (0x008399BF) is let pass where both names have a '.' next
/// (0x008399E8, 0x00839A16) and both characters there are digits (0x00839A46, 0x00839A77): "leaf1.0" answers to
/// "leaf2.0" (0x008399BA). The comparison goes on after such a pass (0x00839A86).
pub fn loose_name_match(wanted: &str, actor: &str) -> bool {
    let wanted: Vec<u16> = wanted.encode_utf16().collect();
    let actor: Vec<u16> = actor.encode_utf16().collect();
    if wanted.is_empty() || wanted.len() != actor.len() {
        return false;
    }
    let dot = u16::from(b'.');
    let digit = |c: u16| u8::try_from(c).is_ok_and(|b| b.is_ascii_digit());
    (0..wanted.len()).all(|i| {
        wanted[i] == actor[i]
            || (i + 1 < wanted.len()
                && wanted[i + 1] == dot
                && actor[i + 1] == dot
                && digit(actor[i])
                && digit(wanted[i]))
    })
}
