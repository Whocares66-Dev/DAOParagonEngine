# Controller Support & Console UI Setup

Paragon includes built-in native controller support on Windows and macOS — supporting Xbox, PlayStation (DualShock 4 / DualSense), and standard HID/XInput gamepads with seamless live switching between keyboard/mouse and controller.

## How It Works

- **Native controller backend:** Movement, analog camera control, proximity/D-Pad targeting, radial wheel logic, Battle Menu quickslots, dialogue/cutscene skipping, party picker controls, text entry, and Xbox/PlayStation button glyph detection are all implemented natively in Paragon.
- **Console UI files (recommended):** The PC release of *Dragon Age: Origins* does not include the console interface: the Battle Menu, the LT Radial Wheel, the floating target capsules, and the controller-native menus (Inventory, Character Record, Skills & Spells, Journal, Area/World Map, Tactics, Store, Party Picker, Character Creation & Import, Save/Load, Options, Dialogue), its minimap, portraits, notifications, loading and saving screens and credits. Awakening and the downloadable campaigns have their own versions of some of them. Paragon plays the Xbox 360 game's own files, unmodified, once they are in your Dragon Age `override` folder.
- **Hot-switching:** Pressing any controller button or moving a stick switches automatically to Controller mode (hiding the mouse cursor and switching to the console UI). Moving the mouse or pressing any keyboard key switches right back to Keyboard & Mouse mode.

---

## Setting Up the Console UI

### 1. Download the Console UI Files

Download **DAO Xbox 360 - Original UI Resources** from the Files tab of [Nexus Mods #7113](https://www.nexusmods.com/dragonage/mods/7113?tab=files).

### 2. Install Them

Run `tools/install_controller_ui.py` (Python 3) on the downloaded `.zip`, or on the folder extracted from it:

**Windows (PowerShell):**

```powershell
python .\tools\install_controller_ui.py "$HOME\Downloads\DAO Xbox 360 Original UI Resources.zip"
```

**macOS / Linux:**

```bash
python3 ./tools/install_controller_ui.py ~/Downloads/"DAO Xbox 360 Original UI Resources.zip"
```

The script copies the files Paragon uses into `vanilla_console_ui/` in your `Documents/BioWare/Dragon Age/packages/core/override/` folder. It gives most of them a `gp_` name, since the console's `inventory.gfx` would otherwise replace the PC's.

If your `override` folder has a `ferelden_on_the_couch` folder from an earlier version of this guide, delete it.

Useful flags:

- `--dest <path>`: install into a custom `override` directory
- `--dry-run`: preview which files would be copied without writing anything
- `--uninstall`: remove the `vanilla_console_ui/` folder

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
| **View / Back / Share** | Open what the first notification is about (a quest, an item, a level up), or the Map with none; close the Book menu |
| **Menu / Start / Options** | Open / close Pause Menu |

### Notable Differences from Vanilla Console

- **D-Pad Up (Tactical Pause):** Vanilla Xbox 360 / PS3 only paused while holding the LT radial wheel and had no standalone pause button. Paragon maps **D-Pad Up** to toggle tactical pause (Spacebar equivalent) and displays the native *Paused* banner.
- **D-Pad Down (Tactical Camera Toggle):** Vanilla console releases did not include PC's overhead tactical camera. Paragon maps **D-Pad Down** to toggle between overhead tactical view and over-the-shoulder view (with **LB / RB** smoothly panning to each party member without rotating while in tactical view).
- **Right Stick Click / R3 (Reset Camera):** Smoothly eases the camera behind your controlled character so you can recenter at any time with a single click.

- **Button names:** Tutorials and prompts name your controller's button (*RT* on Xbox, *R2* on PlayStation) in place of the PC's key.
- **Options:** The Audio/Video tab adds the PC's display and graphics settings and Paragon's FPS limit, and a Paragon tab takes the place of the Online one.
- **Downloadable Content:** The screen lists the content you have installed. Press **Y / Triangle** to switch to your Paragon mods and back, and **A / Cross** to turn the chosen one on or off.

### Menus, Dialogue, & Party Picker

| Context | Input | Action |
| --- | --- | --- |
| **Book Screens** | **LT / RT (L2 / R2)** | Cycle tabs (Journal, Map, Inventory, Character, Skills, Spells/Talents) |
| **Book Screens** | **LB / RB (L1 / R1)** | Switch selected party member |
| **Dialogue / Cutscenes** | **X or B / Square or Circle** | Skip dialogue line or cutscene |
| **Text entry** | **A / Cross** | Type the chosen letter (or type on your keyboard) |
| **Text entry** | **X / Square**, **Y / Triangle** | Delete, space |
| **Text entry** | **LB / L1**, **RB / R1** | Capital, next set of letters |
| **Text entry** | **Start / Options**, **B / Circle** | Confirm, cancel |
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
| `auto` *(default)* | Automatically switches between PC and Console UI based on last input, and detects Xbox vs. PlayStation glyphs from the controller name |
| `xbox` / `on` / `1` | Force Xbox button glyphs (`XBOX`) in controller mode |
| `ps` / `ps3` / `ps4` / `ps5` / `playstation` / `dualsense` | Force PlayStation button glyphs (`PS3`) in controller mode |
| `off` / `disabled` / `pc` / `0` | Disable controller mode and always stay in Keyboard & Mouse UI |

---

## Troubleshooting

- **Controller moves the character, but the UI stays in PC layout:**
  Verify that `battlemenu.gfx` and `radialquickbar.gfx` are inside `Documents/BioWare/Dragon Age/packages/core/override/vanilla_console_ui/`.
- **Wrong button prompts (Xbox icons on a PlayStation controller or vice versa):**
  Some third-party adapters report a PlayStation controller as an Xbox/XInput device. Set `PARAGON_CONTROLLER=ps` (or `PARAGON_CONTROLLER=xbox`) to force your preferred glyph set.
- **Steam Input interfering with native controller input:**
  If launching through Steam, disabling Steam Input for Paragon lets Paragon read your controller natively and detect PlayStation/Xbox glyphs accurately.
