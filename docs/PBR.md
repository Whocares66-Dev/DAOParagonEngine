# PBR textures

Paragon can draw equipment, cloth, props, scenery and the ground with physically based (metallic-roughness) textures. They are optional: a material without them looks as it does in the original game.

## Files

Name the files after the material's original diffuse texture. For `pm_arm_hvye_0d.dds`:

| File | Contents |
| --- | --- |
| `pm_arm_hvye_0d_pbr_base.dds` | Base color (sRGB) |
| `pm_arm_hvye_0d_pbr_orm.dds` | Red: ambient occlusion. Green: roughness. Blue: metallic |
| `pm_arm_hvye_0d_pbr_normalgl.dds` | Optional normal map. The ending depends on its type, see below |
| `pm_arm_hvye_0d_pbr_mask.dds` | Optional. Keeps some of the game's own shading and dyes |
| `<diffuse>_pbr_height.dds` | Optional, for walls, props and the ground. Adds depth, see [Height maps](#height-maps) |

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

## Height maps

A height map makes stones stand out and joints sink in as the camera moves (parallax). It works alone or with the other maps, on walls, props and the ground. Equipment, characters and surfaces with transparent parts do not use it.

- Save the height in the red channel, as linear data with mipmaps. Use BC4 (also called ATI1) or an uncompressed format. DXT1 and DXT5 load too, but they store red coarsely, so gentle slopes turn into steps.
- White is high and black is low. Mid grey (0.5) lies on the surface of the model, so a flat area should be mid grey.
- Black to white is 5.5% of the texture's width. On a texture that covers 3 m, that is about 16 cm. Most surfaces need only part of the range, and one that uses less of it is drawn more precisely. Where a model stretches the texture, the depth follows the direction with the smaller scale.

The depth fades out with distance. The outline of the model does not change, so keep the depth small on corners and thin parts.

## Keeping the game's shine

The game's shine map can be much brighter than a rough surface reflects, above all in shade, where the reflection of the room may be nearly all the light a wall has. With new maps such a place can turn black, or an old copper roof lose its color.

On walls and props, the blue channel of `<diffuse>_pbr_mask.dds` brings the game's own shine back where it is stronger than the new one. White keeps all of it and black none. Paint only the parts that need it and leave red and green black. Save it as linear data; the size in pixels can differ from the other maps.

## Ground

Outdoor levels paint their ground from a palette, one texture that holds up to eight kinds of ground. Name the files after it, as in `ost000a__pal_pbr_height.dds` and `ost000a__pal_pbr_native_orm.dds` for the ruins of Ostagar. The normal map endings work here too, and so do a base color and ORM pair.

- Lay the maps out exactly as the palette: two columns of four squares. Each square has a border an eighth of its width, where the texture continues around its edge. The size in pixels can differ.
- A height map's width is that of one square without its border. Make squares you have not painted mid grey.
- Where two kinds of ground meet, the higher one shows, so stones stick out of the dirt around them.
- The ground uses these maps at the two highest settings of **Graphics Detail**.

## Installing

Pack the files as a mod, which players can turn on and off under **Downloadable Content → Paragon Mods**:

```text
Documents/BioWare/Dragon Age/Paragon/Mods/my_textures/
├── modinfo.json
└── override/
    └── (the .dds files)
```

[`MODDING.md`](MODDING.md) describes `modinfo.json` and single-file ZIP64 `.pak` archives (`STORE`, `DEFLATE`, or `ZSTD`), which work in both `Paragon/Mods/` and `packages/core/override/`. Loose files and `.pak` archives placed directly in `packages/core/override/` take priority over mods.
