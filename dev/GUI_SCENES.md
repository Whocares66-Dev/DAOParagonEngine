# The game's interface scenes, and Paragon's (#19)

The outline of the interface as a whole: every scene the exe makes (DAOLib `dev/GUI.md`, "Table of the 61 scenes", read from DragonAgeGUISystem's constructor 0x00613B40), whether a player meets it in normal play of the campaign, what opens it, and where Paragon is with it. "Has" means its movie plays from the install over Paragon's data tree and its main action works; the details left are on the issues. Kept up to date as scenes are added.

Normal play: met by a player of the campaign with no console, debug option or online service. "Inside" a scene: shown by another scene's movie, not a scene of its own.

| id | scene | movie | normal play | what opens it | Paragon |
|---|---|---|---|---|---|
| 0x00 | CharacterRecord | characterrecord | yes | C, the navbar; `ToggleFullScreenGUI CharacterRecord` | has (gui.rs, gui_paperdoll.rs) |
| 0x01 | CharGen | chargen | yes | StartCharGen (mode 11), the start menu's New Game | has (gui.rs, gui_appearance.rs) |
| 0x03 | ContextMenu | (no movie in the install) | no | GameModeExplore's set-up only | none needed |
| 0x04 | Conversation | conversation | yes | the dialogue and cutscene modes | has (gui.rs, dialogue.rs) |
| 0x05 | Cutscene | cutscene | no (none found) | nothing found: a script's cutscene shows the Conversation scene (GameModeCutscene's enter, GUI slot 0x88 = `ShowScene(4)` 0x00610860; seen in play, #222); the movie itself is two 16:9 bars and a top subtitle box on `Cutscene.SubtitleText`, no skip prompt | none needed (the conversation movie is played in mode 5, gui.rs) |
| 0x06 | Debug | debug | no | debug key | none |
| 0x07 | Main | MainUI (no movie) | no | not used in play (the HUD is split) | none needed |
| 0x08 | Inventory | inventory | yes | I, the navbar; OpenInventory; a container's use (the loot panel, `GUIInventory.ShowContainer`) | has (gui.rs; loot panel, radial menu's equip, gift, take, put, use, destroy) |
| 0x09 | Journal | journal | yes | J, the navbar | has (gui_journal.rs: quests and the codex) |
| 0x0A | SpellsTalents | abilities (set at show) | yes | P, the navbar | has, this branch (gui_abilities.rs) |
| 0x0D | Skills | abilities (set at show) | yes | K, the navbar | has, this branch (gui_abilities.rs) |
| 0x0E | Loading | load_town | yes | GameModeLoading kinds 2, 4, 8 | has (loadscreen.rs) |
| 0x0F | Map | map | yes | M, the navbar | has (gui_map.rs) |
| 0x10 | WorldMap | worldmap | yes | OpenPrimaryWorldMap, an area's exit to the map; the loading screen of a journey | has (gui_map.rs) |
| 0x11 | Options | optionsmenu | yes | the Escape menu's and the start menu's Options | has (gui_options.rs) |
| 0x12 | StartMenu | startmenu2 | yes | GameModePregame's enter, ShowStartMenu | has (gui.rs, gui_credits.rs) |
| 0x13 | DeathScreen | deathscreen | yes | GM_DEAD (the party's death, ShowDeathScreen) | has (gui_death.rs) |
| 0x14 | MainMenu | mainmenu | yes | Escape, the navbar | has (gui.rs) |
| 0x15 | SaveLoad | saveload | yes | the Escape menu's, the start menu's and the death screen's Save and Load | has (gui_saves.rs) |
| 0x16 | Chanters | chanters | yes | ShowChantersGUI (the Chanter's boards) | has (gui_chanters.rs) |
| 0x17 | Tactics | tactics | yes | \, the navbar | has (gui_tactics.rs) |
| 0x18 | GeneralScoreboard | (no movie) | no | ShowGeneralScoreboardGUI | none needed |
| 0x19 | ChampionshipScoreboard | (no movie) | no | ShowChampionshipScoreboardGUI | none needed |
| 0x1A | TournamentScoreboard | (no movie) | no | ShowTournamentScoreboardGUI | none needed |
| 0x1B | PartyPicker | partypicker | yes | ShowPartyPickerGUI (camp, the world map's leave), mode 12 | has (gui_party.rs) |
| 0x1C | ArmyControl | armycontrol | the Battle of Denerim's army commands (inferred) | the HUD set | played with the HUD; its data not served |
| 0x1D | DebugOptions | debugoptions | no | debug | none |
| 0x1E | PopupLayer | popuplayer | yes | ShowPopup, the movies' dialog boxes, the tutorials | has (gui_popup.rs, gui_tutorials.rs; the text field: the dog's name) |
| 0x1F | FadeMap | fademap | yes (the Broken Circle's Fade) | OpenFadeMap (a Fade pedestal's use); left by a pin's travel or the Hide full screen binding | has, rough (gui_fademap.rs: the fade_map pins) |
| 0x20 | Store | store | yes | OpenStore | has (gui_store.rs, store.rs) |
| 0x21 | LightLoading | load_light | yes | GameModeLoading kind 5 | has (loadscreen.rs) |
| 0x22 | FadeToBlackLoading | load_fade | no (never chosen: GUI.md, "Loading screen choice") | none found | none needed |
| 0x23 | CustomLoading | load_custom (no movie) | no | never chosen | none needed |
| 0x24 | Saving | savescreen | yes | a save (GameModeLoading kind 3: the mode's enter shows it, its leave plays its Outro) | has (saving.rs, gui.rs): manual, quick (F5) and auto saves in the loading mode under it, the HUD up |
| 0x25 | ItemUpgrade | itemupgrade | yes (runes: Sandal, the camp; Bodahn) | OpenItemUpgradeGUI | has, rough (gui_upgrade.rs; the rune slots: paragon-script's runes.rs) |
| 0x26 | Crafting | crafting | yes | ShowCraftingGUI (the crafting items, the camp) | has (gui_crafting.rs) |
| 0x27 | Login | login | no (online) | the start menu's online buttons | none |
| 0x28 | NavBar | navbar | yes | the HUD set | has (hud.rs, gui.rs) |
| 0x29 | Quickbar | quickbar | yes | the HUD set | has (hud.rs, gui.rs) |
| 0x2A | Minimap | minimap | yes | the HUD set | has (gui_map.rs) |
| 0x2B | Portraits | portraits | yes | the HUD set | has (gui_portrait.rs) |
| 0x2C | Notifications | notifications | yes | the HUD set | has (gui_approval.rs: approval, alerts) |
| 0x2D | Tooltips | tooltips | yes | always up | has (gui.rs, hud.rs) |
| 0x2E | LevelUp | levelup | yes | a level's points: the portrait's and the record's level-up | has (gui.rs, spending.rs) |
| 0x2F | FloatyLayer | floatylayer | yes | always up | has (gui.rs) |
| 0x30 | Slideshow | slideshow | yes (the epilogue) | BeginSlideshow: a forced conversation with no participants, dialogue mode showing this scene in place of the Conversation's | has, rough (dialogue.rs, gui.rs: `Conversation.NPCLine` and `Conversation.Picture`) |
| 0x31 | LoginConnecting | loginconnecting | no | online | none |
| 0x32 | PurchaseConfirm | purchaseconfirm | no | the online store | none |
| 0x33 | LoginNewAccount | loginnewaccount | no | online | none |
| 0x34 | PRCContentManager | prccontentmanager | no (downloadable content) | the start menu's Downloadable Content | none (the menu's buttons given back, gui.rs) |
| 0x35 | LoginViewTOS | loginviewtos | no | online | none |
| 0x36 | GUIScreenshots | guiscreenshots | no | the achievement screenshots | none |
| 0x37 | GUIAchievementUnlocked | guiachievementunlocked | yes (an achievement) | the achievements' unlock (inferred) | **missing** (no achievements kept) |
| 0x38 | GUICommunityFeatures | guicommunityfeatures | no | online | none |
| 0x39 | ContentInstalling | contentinstalling | no | downloadable content | none |
| 0x3A | ItemExamine | itemexamine | yes | the inventory's, the store's and the item upgrade's radial menu's Inspect | has, this branch (gui_examine.rs) |
| 0x3B | BookBack | bookback | yes | with every book scene (`b` bit 8) | has (loaded into the book screens' movies, gui.rs) |
| 0x3C | BookFront | bookfront | yes | with the book scenes | has (gui.rs) |
| 0x3D | PurchasingContent | purchasingcontent | no | the online store | none |
| 0x3E | Credits | credits | yes | the start menu's Credits, the end of the game | has (gui_credits.rs) |
| 0x3F | NewGame | newgame | no (the add-ins' campaign choice, inferred) | the start menu's New Game with add-in campaigns | none |

Inside other scenes, not scenes of their own: the radial menu (the inventory's, the store's and the item upgrade's `RadialMenu_mc`, its right click on an item: no radial menu on the quickbar or in the world, GUI.md), the loot panel (the inventory's container view), the codex (the journal's tabs), the gift (the radial menu's Gift, `GameModeController.GiftItem`), the dog's name (a popup with a text field), the ability targeting (the world's cursor and the quickbar, no scene), the quickbar's other rows (the quickbar's own expand, `Party.QuickbarExpandValue`), the character record's tabs (the record's own pages).
