# Controller Support & Console UI Setup

Paragon includes built-in native controller support on Windows, macOS and Linux — supporting Xbox, PlayStation (DualShock 4 / DualSense), and standard HID/XInput gamepads with seamless live switching between keyboard/mouse and controller.

## How It Works

- **Native controller backend:** Movement, analog camera control, proximity/D-Pad targeting, radial wheel logic, Battle Menu quickslots, dialogue/cutscene skipping, party picker controls, and Xbox/PlayStation button glyph detection are all implemented natively in Paragon. **No Windows `.dll`, `.asi` loader, or Steam Input wrapper is required.**
- **Console UI assets (recommended):** *Dragon Age: Origins* on PC did not ship the Xbox 360 / PS3 Scaleform `.gfx` interface screens. To get the full console HUD (Battle Menu, LT Radial Wheel, floating target capsules) and controller-native menus (Inventory, Character Record, Skills & Spells, Journal, Area/World Map, Tactics, Store, Party Picker, Character Creation & Import, Save/Load, Options, Dialogue), install the UI asset files from **[Ferelden on the Couch](https://www.nexusmods.com/dragonage/mods/7113)** into your Dragon Age `override` folder.
- **Hot-switching:** Pressing any controller button or moving a stick switches automatically to Controller mode (hiding the mouse cursor and switching to the console UI). Moving the mouse or pressing any keyboard key switches right back to Keyboard & Mouse mode.

---

## Setting Up the Console UI

### 1. Download Ferelden on the Couch

Download the main archive of **[Ferelden on the Couch](https://www.nexusmods.com/dragonage/mods/7113)** from Nexus Mods.

> Paragon only needs the console UI asset files (`.gfx`, `.dds`, `_dat.xml`, and `.tlk`) from the archive. You do **not** need its Windows `.dll` / `.asi` plugin files or any ASI loader.

### 2. Extract into `packages/core/override`

#### Option A: Helper Script (Recommended)

Run `tools/install_controller_ui.py` (Python 3, no external dependencies for `.zip`; uses `7z`/`bsdtar` if installed for `.7z`/`.rar`, or accepts an already-extracted folder):

**Windows (PowerShell):**

```powershell
python .\tools\install_controller_ui.py "$HOME\Downloads\Ferelden on the Couch*.zip"
```

**macOS:**

```bash
python3 ./tools/install_controller_ui.py ~/Downloads/ferelden-on-the-couch.zip
```

The script automatically locates your `Documents/BioWare/Dragon Age/packages/core/override/` folder, copies only the required UI assets into a clean `ferelden_on_the_couch/` subfolder, skips Windows DLL/ASI files, and verifies that the required movies are present.

Useful flags:

- `--dest <path>` — install into a custom `override` directory
- `--dry-run` — preview which files would be copied without writing anything
- `--uninstall` — cleanly remove the `ferelden_on_the_couch/` subfolder

#### Option B: Manual Installation

1. Extract the downloaded archive to a temporary folder.
2. Create a subfolder named `ferelden_on_the_couch` inside your Dragon Age `override` directory:
   - **Windows:** `Documents\BioWare\Dragon Age\packages\core\override\ferelden_on_the_couch\`
   - **macOS:** `~/Documents/BioWare/Dragon Age/packages/core/override/ferelden_on_the_couch/`
3. Copy all console UI asset files from the archive into that folder:
   - `battlemenu.gfx`, `radialquickbar.gfx`, and all `gp_*.gfx` files
   - All `atl_daogp*` / `atl_gp*` texture atlases (`.dds` and `_dat.xml`) and `daogp_*.dds` icons
   - Console string tables (`daogamepad_*.tlk`)
4. Do **not** copy `.dll`, `.asi`, `.exe`, or `.ini` files from the mod.

### 3. Launch and Play

Start Paragon (`paragon.exe` / `DAOParagon.app`) with your controller connected and press any button or move a stick — the UI will switch automatically to the console interface with Xbox or PlayStation prompts matching your controller.

---

## Controls Reference

Button labels below are shown as **Xbox / PlayStation**.

### Exploration & Combat

| Input | Action |
| --- | --- |
| **Left Stick** | Move character |
| **Right Stick** | Orbit / pitch camera |
| **Right Stick Click (R3)** | Smoothly reset camera behind character |
| **Left Stick Click (L3)** | Toggle interactable object highlight (Tab equivalent) |
| **A / Cross** | Interact with highlighted object / basic attack / confirm AoE spell cast |
| **X, Y, B / Square, Triangle, Circle** | Battle Menu quickslots 1–3 (or **B / Circle** cancels AoE targeting) |
| **Hold RT / R2 + X, Y, B** | Battle Menu quickslots 4–6 (Page II) |
| **Hold LT / L2** *(or toggle via Options)* | Open Radial Wheel (pauses game; access abilities, spells, potions, poisons, traps, sustained modals, plot items, tactics, party orders, and menu shortcuts) |
| **LB / L1**, **RB / R1** | Switch to previous / next party member (smoothly pans to them in tactical view without rotating) |
| **D-Pad Left / Right** | Cycle previous / next target in view |
| **D-Pad Up** | Pause / unpause game (Spacebar equivalent) |
| **D-Pad Down** | Toggle Tactical / Over-the-shoulder camera |
| **View / Back / Share** | Open / close the Book menu (Character, Inventory, Skills, Spells/Talents, Journal, Map) |
| **Menu / Start / Options** | Open / close Pause Menu |

### Notable Differences from Vanilla Console

- **D-Pad Up (Tactical Pause):** Vanilla Xbox 360 / PS3 only paused while holding the LT radial wheel and had no standalone pause button. Paragon maps **D-Pad Up** to toggle tactical pause (Spacebar equivalent) and displays the native *Paused* banner.
- **D-Pad Down (Tactical Camera Toggle):** Vanilla console releases did not include PC's overhead tactical camera. Paragon maps **D-Pad Down** to toggle between overhead tactical view and over-the-shoulder view (with **LB / RB** smoothly panning to each party member without rotating while in tactical view).
- **Right Stick Click / R3 (Reset Camera):** Smoothly eases the camera behind your controlled character so you can recenter at any time with a single click.

### Menus, Dialogue, & Party Picker

| Context | Input | Action |
| --- | --- | --- |
| **Book Screens** | **LT / RT (L2 / R2)** | Cycle tabs (Journal, Map, Inventory, Character, Skills, Spells/Talents) |
| **Book Screens** | **LB / RB (L1 / R1)** | Switch selected party member |
| **Dialogue / Cutscenes** | **X or B / Square or Circle** | Skip dialogue line or cutscene |
| **Party Picker** | **Left Stick / D-Pad / LB / RB** | Cycle companions left/right across the stage |
| **Party Picker** | **Right Stick** | Pan camera |
| **Party Picker** | **A / Cross** | Add / remove highlighted companion |
| **Party Picker** | **Y / Triangle** | Clear party selection |
| **Party Picker** | **B or Start / Circle or Options** | Confirm party and exit |

---

## Configuration (`PARAGON_CONTROLLER`)

Controller mode works automatically by default, and can be overridden with the `PARAGON_CONTROLLER` environment variable:

| Value | Behavior |
| --- | --- |
| `auto` *(default)* | Automatically switches between PC and Console UI based on last input, and detects Xbox vs. PlayStation glyphs from the controller |
| `xbox` / `on` / `1` | Force Xbox button glyphs (`XBOX`) in controller mode |
| `ps` / `ps3` / `ps4` / `ps5` / `playstation` / `dualsense` | Force PlayStation button glyphs (`PS3`) in controller mode |
| `off` / `disabled` / `pc` / `0` | Disable controller mode and always stay in Keyboard & Mouse UI |

---

## Troubleshooting

- **Controller moves the character, but the UI stays in PC layout:**
  Verify that `battlemenu.gfx` and `radialquickbar.gfx` are inside your `Documents/BioWare/Dragon Age/packages/core/override/` folder (or a subfolder such as `ferelden_on_the_couch/`).
- **Wrong button prompts (Xbox icons on a PlayStation controller or vice versa):**
  Some third-party adapters report a PlayStation controller as an Xbox/XInput device. Set `PARAGON_CONTROLLER=ps` (or `PARAGON_CONTROLLER=xbox`) to force your preferred glyph set.
- **Steam Input interfering with native controller input:**
  If launching through Steam, disabling Steam Input for Paragon lets Paragon read your controller natively and detect PlayStation/Xbox glyphs accurately.
