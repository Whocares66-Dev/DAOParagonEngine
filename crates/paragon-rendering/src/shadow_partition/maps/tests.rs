use super::*;
use crate::shadow_maps::{CREATED_REACHES, DETAIL_MOST, FAR_REACH_SQUARED_CREATED};

/// The maps a level given while the game runs makes (`SetGraphicsDetailLevel`, which sets the flag for any level
/// but 0).
fn maps_at(maps: &mut ShadowMaps, level: i32) -> Option<Maps> {
    maps.set_graphics_detail_level(level);
    maps.maps()
}

/// 0x00455580 and 0x004518E0: no maps while off or at level 0; a side of 512 at 1 and 2 and 1024 at 3; the near map
/// blurred from 2.
/// Create 0x00455580 (0x004556AD): at level 0 no maps are made. (0x0045569E): levels 1 and 2 make maps of side 512.
/// (0x004555AE): level 3 makes maps of side 1024.
/// SetDetailLevel 0x004556E0 (Shutdown and Create, 0x0045571E and 0x00455723): a level changed while the game runs
/// remakes the maps at its own side: 2 to 3 gives 1024, 3 to 2 gives 512, to 0 they go and from 0 they come back.
/// BlurPartition 0x004518E0: at detail 2 and 3 (`CMP [0x00BF22C8], 0x2`, `JL` at 0x004518E7) the near map is
/// blurred; below detail 2 the `JL` at 0x004518E7 returns, and the near map is left as drawn.
#[test]
fn the_levels_give_the_maps_side_and_the_near_blur() {
    let maps = |size, near_blurred| Some(Maps { size, near_blurred });
    let mut at = ShadowMaps::default();
    for (level, made) in [
        (2, maps(512, true)),
        (DETAIL_MOST, maps(1024, true)),
        (2, maps(512, true)),
        (0, None),
        (1, maps(512, false)),
        (0, None),
        (3, maps(1024, true)),
    ] {
        assert_eq!(maps_at(&mut at, level), made, "level {level}");
    }
    assert_eq!((SIDE, SIDE_AT_MOST_DETAIL, NEAR_BLUR_FROM), (512, 1024, 2));
    assert_eq!(maps_at(&mut at, 0), None);
    at.set_enabled(true);
    assert_eq!(at.maps(), None, "the shadows option on makes none at level 0 either");
    // Each level given to maps fresh from the start, then the shadows option switched on: level 0 makes none, by
    // the same level's path; the near map is blurred from detail 2.
    for (level, made) in [
        (0, None),
        (1, maps(512, false)),
        (NEAR_BLUR_FROM, maps(512, true)),
        (DETAIL_MOST, maps(1024, true)),
    ] {
        let mut fresh = ShadowMaps::default();
        fresh.set_graphics_detail_level(level);
        fresh.set_enabled(true);
        assert_eq!(fresh.maps(), made, "fresh at level {level}");
    }
    // BlurPartition 0x004518E0: with the flag clear (`TEST [0x00C1E7E4], 0x3` at 0x004518F0) nothing is blurred: at
    // detail 3 with the maps switched off there is no near map to blur.
    maps_at(&mut at, DETAIL_MOST);
    at.set_enabled(false);
    assert_eq!(at.maps(), None);
}

/// Create 0x00455580 (0x004555E6 to 0x00455631): the maps are made reaching 10 m (0x00AE72F8) and the square root
/// of the far reach squared (900 in the image at 0x00BF20B4), 30 m, until a level changes while the game runs.
#[test]
fn create_0x00455580_makes_the_maps_with_the_created_reaches() {
    assert_eq!(CREATED_REACHES, (10.0, 30.0));
    assert_eq!(FAR_REACH_SQUARED_CREATED.sqrt(), CREATED_REACHES.1);
    let maps = ShadowMaps::default();
    assert_eq!(maps.reaches(), CREATED_REACHES);
}

/// BlurPartition 0x004518E0: any partition but 0 returns at 0x004518EE, so the maps carry the near map's blur alone
/// and no far one (the pattern below names every field: a far blur added to `Maps` fails it).
#[test]
fn blur_partition_0x004518e0_blurs_partition_0_alone() {
    let mut maps = ShadowMaps::default();
    let Some(Maps { size: _, near_blurred }) = maps_at(&mut maps, DETAIL_MOST) else {
        panic!("the maps are on at detail 3");
    };
    assert!(near_blurred);
}
