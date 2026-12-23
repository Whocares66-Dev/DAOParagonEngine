# PBR textures

Paragon can draw equipment, cloth, props and scenery with physically based (metallic-roughness) textures. They are optional: a material without them looks as it does in the original game.

## Files

Name the files after the material's original diffuse texture. For `pm_arm_hvye_0d.dds`:

| File | Contents |
| --- | --- |
| `pm_arm_hvye_0d_pbr_base.dds` | Base color (sRGB) |
| `pm_arm_hvye_0d_pbr_orm.dds` | Red: ambient occlusion. Green: roughness. Blue: metallic |
| `pm_arm_hvye_0d_pbr_normalgl.dds` | Optional normal map. The ending depends on its type, see below |
| `pm_arm_hvye_0d_pbr_mask.dds` | Optional. Keeps some of the game's own shading and dyes |

Base color and ORM are both required. Without a normal map, the original one is used. Save the files with mipmaps.

To keep the original color of scenery, props or cloth, supply only `<diffuse>_pbr_native_orm.dds` in place of the base color and ORM files.

A weapon or shield can have its own look even if it shares a texture with others. Name its files after the item instead, as in `gen_im_wep_mel_lsw_rev_pbr_base.dds`. Material tiers do not dye these.

## Normal maps

Pick the ending that matches how the map was made:

| Ending | Type |
| --- | --- |
| `_pbr_normalgl.dds` | Standard OpenGL normal map (green points up), as Blender bakes |
| `_pbr_normaldx.dds` | Standard DirectX normal map (green points down), as Unreal uses |
| `_pbr_normal.dds` | The game's own format, with X in alpha and Y in green (pointing down) |

"DirectX" is only the name of the convention. It works on every platform. If bumps look like dents, use the other standard ending.

If materials share a diffuse texture but not a normal map, add the original normal map's name to yours, as in `fci_iwood1_d_pbr_normalgl_fci_iwood1s_n.dds`.

## Keeping the game's shine

The game's shine map can be much brighter than a rough surface reflects, above all in shade, where the reflection of the room may be nearly all the light a wall has. With new maps such a place can turn black, or an old copper roof lose its color.

On walls and props, the blue channel of `<diffuse>_pbr_mask.dds` brings the game's own shine back where it is stronger than the new one. White keeps all of it and black none. Paint only the parts that need it and leave red and green black. Save it as linear data; the size in pixels can differ from the other maps.

## Installing

Pack the files as a mod, which players can turn on and off under **Downloadable Content → Paragon Mods**:

```text
Documents/BioWare/Dragon Age/Paragon/Mods/my_textures/
├── modinfo.json
└── override/
    └── (the .dds files)
```

[`modding.md`](modding.md) describes `modinfo.json`. Files can also go straight into `packages/core/override/`, which takes priority over mods.
