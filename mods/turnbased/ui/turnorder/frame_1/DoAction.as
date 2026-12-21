// The turn order bar (dev/UI.md, "The turn order bar"), ActionScript 2 for
// the game's Scaleform GFx 3. Built into turnorder.swf by tools/movie.py.
//
// Three times a second it asks the plugin for the view (TB_GetView, one
// string: src/core/Bar.h) and, when it changed, draws it: a card per turn to
// come along the top of the screen, the current one first and larger, a
// divider before the next round, and under them whose turn it is and what
// the player has left. A card clicked centres the camera on its combatant
// (TB_Focus); the button at the end ends the player's turn (TB_EndTurn).
// With more fighting than the row holds, a golden arrow at an end of the row
// moves it along the list (TB_Scroll).
// When the fight is over it drops the cards, their portraits with them, and
// says so (TB_Cleared): the plugin releases the portraits it rendered only
// then, as the game's screens let go of theirs before releasing them.
//
// And, for a tester, a portrait put up large with what it is under it
// (TB_GetShow; drawShow, near the end), a fight on or not.
//
// Outside the game there is no plugin to ask, and it draws a sample fight,
// so the look can be checked in any Flash player.

var BAR_VERSION = 14;
var CARD = String.fromCharCode(30);
var FIELD = String.fromCharCode(31);

// The words in the player's language (core/I18n.h, dev/I18N.md). English is
// the key: tr("Delay") is "Delay" until the plugin's catalog has another
// word for it, and trf("{0} s left", n) fills {0}, {1}, ... after the
// translation, so that a language may put them in any order. Asked of the
// plugin once, the first time a word is wanted; outside the game, English.
// tools/i18n.py extracts every tr("...") and trf("...") of this file.
var WORDS = null;
function loadWords()
{
    WORDS = {};
    if (!inGame)
    {
        return;
    }
    var all = flash.external.ExternalInterface.call("TB_GetWords");
    if (all == undefined || all == null)
    {
        return;
    }
    var lines = String(all).split(String.fromCharCode(30));
    for (var i = 0; i < lines.length; i++)
    {
        var pair = lines[i].split(String.fromCharCode(31));
        if (pair.length == 2 && pair[1].length > 0)
        {
            WORDS["w_" + pair[0]] = pair[1];
        }
    }
}
function tr(english)
{
    if (WORDS == null)
    {
        loadWords();
    }
    var said = WORDS["w_" + english];
    return said == undefined ? english : said;
}
function trf(english)
{
    var out = tr(english);
    for (var i = 1; i < arguments.length; i++)
    {
        out = out.split("{" + (i - 1) + "}").join(String(arguments[i]));
    }
    return out;
}

// A card is a medallion, the party bar's own (portraits.gfx, Portrait1_mc,
// drawn at 114 px; here at CARD_W): its backplate, a painted background, the
// portrait, the red health arc and the gold ring, all the game's textures
// by name (build/research/portrait_art/README.md, 2026-09-30).
var CARD_W = 60;
var CARD_H = 60;
// With twelve in the order (Redcliffe's square, 2026-10-03) Delay and End
// lay under the minimap. For an hour the cards stood 3 apart and the strip
// gave way to the left of the middle; then the user: "Maybe instead of
// shifting the portraits we have 10 instead of 12? ... Large fights like
// these are going to overflow anyway", and "let's make it 10". The bar
// shows ten (core's TurnView::kShown), the gap is what it was, the strip is
// centred, and its buttons end 30 screen pixels short of the minimap at
// 1600 x 1000 (issue 14).
var GAP = 5;
var ART = CARD_W / 114;
var END_W = 78; // End, on the inventory's leather button (190 x 32 at full size)
var END_H = 30;
var CAPTION_W = 230; // the caption's strip under the bar
var CAPTION_H = 30;
var DIVIDER = 30;
var TOP = 14;
// Where the bar stands on the screen, and at what size (issue 107). The game draws its
// own interface at its size in pixels whatever the resolution; this movie's stage is
// scaled to the view (showAll), so the bar grew with the resolution and, at 16:9,
// where the stage is not letterboxed, rode up onto the game's buttons along the top
// (the user, 2026-10-10, at 1920 x 1080: "seems the ui scales w/ resolution while
// native ui doesn't? we should size it the way it looked during testing and keep it
// that way"). So the bar is held at the size it was laid out and looked at, 1.25
// pixels a stage unit (a 1600 x 1000 view), its top 50 pixels under the view's, as
// it was there; on a view narrower than that it is as small as showAll makes it,
// which is what fits beside the minimap.
var LOOK = 1.25;
var BAR_PIXELS = 50;
// How much of End's and Delay's art shows, of the height it is drawn in: a lip, the
// leather face, a dark edge and the shadow's line under it. Measured in the game's
// frame, row by row down the buttons' middle: 34 px of the 37.5 a button drawn 30
// units high takes at 1.25 px a unit. (Taken for 24 of 30 at first, the lettering's
// foot read as the edge; the two then stood with nothing between them.)
var BUTTON_SHOWS = 34 / 37.5;
// The minimap, which the game draws at its size in pixels in the view's top right
// corner: the bar's right end keeps this far from the view's right edge (the map is
// 187 px wide), where a narrow view would have End and Delay under it (seen at
// 1024 x 768).
var MINIMAP_PIXELS = 200;
var barTop = 0;    // the bar's top on the stage, as the view was last measured (measureView)
var barScale = 1;  // and its size against the stage's own
var barRight = 0;  // and how far right it may reach on the stage
var viewRight = STAGE_W;  // the view's right edge and its foot, on the stage
var viewBottom = STAGE_H;
var viewPixel = 1;        // and a pixel of the view, in stage units
// The current card, the size of the party bar's portraits, selector and all
// (the user): in play their arcs measure 59 px against a card's 41 at 100,
// so the frame 72 against 50 (play test 5's capture, 2026-09-30).
var CURRENT_SCALE = 143;

// More fighting than the row holds (issue 23): an arrow at each end of the
// row, and a click moves the row along the turns to come (TB_Scroll; where
// the row stands is the plugin's to say, core/BarWindow.h). The user,
// 2026-10-03: "What if we had arrows to the left and right of the ends of
// the portraits, I think there are some golden arrows in the game zone
// resources. Clicking on the right arrow moves down the list and shows
// portraits beyond 10. Left arrow moves back. No arrows should be shown if
// there are 10 or fewer portraits. If unable to move last or right, the
// corresponding arrow is hidden."
//
// The art is the level-up screen's own golden arrows, the ones that lower
// and raise an attribute (levelup.gfx's AttributePlusButton and its twin,
// which chargen.gfx has too; read with FFDec's tags, 2026-10-03): a 40 x 40
// texture each with the gold in the middle of it, 14 wide and 25 tall, drawn
// here at its own size, and a glowing outline of the same that the game
// fades in under the pointer. `left` and `top` are where the gold begins in
// its texture. All four are in the shared atlas, as the cards' own art is.
// Should one not load in the game, the next to try, by the same table:
//   the abilities screen's character arrows (abilities.gfx, charselctL_m),
//     35 x 30, the gold 26 x 21 at 2, 1: abilities_IA7 (earlier) and
//     abilities_IB5 (later), no outline of their own shape;
//   the journal's (journal.gfx), 42 x 42, the gold 24 x 20 at 9, 11:
//     journal_IDC and journal_IE2, lit journal_IDE and journal_IE4.
var ARROW_BOX = 40;
var ARROW_W = 14;
var ARROW_H = 25;
var ARROWS = [
    {art: "levelUp_I9B", lit: "levelUp_I9E", left: 11, top: 8}, // to earlier turns
    {art: "levelUp_I94", lit: "levelUp_I96", left: 15, top: 8}  // to later ones
];
// From the row to an arrow, and from the right arrow on to End and Delay.
// With these the buttons end 8 further right than they did at their
// furthest, with ten cards and a round's divider: 31 screen pixels short of
// the minimap at 1600 x 1000, where they were 41 short (issue 14's
// measure: the minimap's frame begins at 1124 of the stage). The cards'
// gap stays 5: the user allowed 4 "if necessary to make them fit", and the
// pictures did not ask for it.
var ARROW_GAP = 6;
var ARROW_CLEAR = 8;

var GOLD = 0xF0C850;
// The bar's lettering: the colour of the place's name under the minimap, measured in
// the game's frame (203, 183, 137), where it had been the gold above (the user,
// 2026-10-10: "make the text not yellow but the lighter like location name").
var LETTER = 0xCBB789;
var PARCHMENT = 0xE8DFC8;
var INK = 0x14100C;
// A glow behind a medallion by its side (issue 13; the user, 2026-10-03:
// "a red glow around the portraits of enemies ... and a blue glow around
// allies that are not the party"). The red and the blue are those of the
// rings the game draws on the ground under an enemy and under an ally.
// And yellow for the party (issue 25; the user, 2026-10-03: "Should we have
// glowing yellow circles around the party portraits instead of the arrows?
// It would match the selection circles, just as blue and red match the
// allies and enemies", and of the two side by side in the sample: "Yeah go
// with that"). Its mark was a gold arrow under its cards until then. The
// yellow is chosen by eye to stand off the cards' gold rings, not read out
// of the game. By side, so a companion playing by its tactics has it too,
// where the arrow was for the cards the player commands.
var SIDE_GLOW = [0xFFD21E, 0x3C9CF0, 0xE82C1C]; // party, ally, enemy (core's Side)
// The glow itself is the side's colour whole as far as the medallion's rim,
// then fading to nothing by a radial gradient (sideGlow(), below; issue 63; the user, 2026-10-08: "The colors around the portraits
// seem pixelated ... Aren't they supposed to be Flash?"). Until then it was
// five circles drawn wider and fainter outwards, and the game smooths no
// vector edge as a Flash player does: seen in its own screenshot at four
// times the size, each glow had stepped edges and five bands beside the
// textures' soft ones. (Tried first and taken out the
// same evening: the party bar's glow for its selected member, Portraits_I60,
// in the side's colour. The colour took, and the user: "Every portrait looks
// selected now".)
var SIDE_GLOW_FULL = 26.5; // the medallion's rim, in the card's pixels
var SIDE_GLOW_OUT = 34;    // where the glow has faded to nothing
var SIDE_GLOW_ALPHA = 80;
// The game's interface sounds, by their rows of its table of them (sound_gui,
// table 152: read in the running game, 2026-10-08), played as its own movies
// play theirs: fscommand("PlayGUISound", row + " Click").
// "book arrow click", SoundEvents.ST_BOOK_ARROW_CLICK in the movies: the
// arrows that page from one character to the next in the book screens.
var BOOK_ARROW_CLICK = 100;
// "button": the click of the game's every plain button (its Behaviour.PushButton
// has SoundEvents.ST_BUTTON unless told otherwise), for End and Delay (the
// user, 2026-10-08: "The delay and end buttons should also play sounds same
// as other button clicks").
var BUTTON_CLICK = 1;
// "select character": what the engine plays as a click on a portrait of the
// party bar makes that member the one selected. No movie of the game's names
// it (the party bar's portraits leave the click to the engine), so it has no
// constant in SoundEvents. The same sound file as the book's arrows, as it
// happens (gui_button2).
var SELECT_CHARACTER = 43;
// A fighter's name under the bar has the colour its name has over its head in
// the world: the game's own for its rank (issue 65; the user, 2026-10-08: "No
// need to say \"a boss\" when enemy is a boss. That can already be
// distinguished from the color of their name text above the actor. Actually
// we should color the name text under the portrait the same"). The game's
// floating names ask its table of ranks for it (Floaty.GetCreatureRankColour:
// ExternalCommands.Get2DAValue(TABLE_CREATURERANKS, rank, HASH_COLOR)), and so
// does this: white for the common, yellow a lieutenant, orange a boss, as the
// table has them (read in the running game, 2026-10-08). A rank the table has
// no row for (the party's own) keeps the caption's parchment.
var TABLE_CREATURERANKS = 174;
var HASH_COLOR = "3521861138";
var rankColours = [];
function rankColour(rank)
{
    if (!inGame || rank == undefined)
    {
        return PARCHMENT;
    }
    if (rankColours[rank] == undefined)
    {
        _root.fsc_retval = "";
        fscommand("Get2DAValue", TABLE_CREATURERANKS + " " + rank + " " + HASH_COLOR);
        var answer = Number(_root.fsc_retval);
        rankColours[rank] = String(_root.fsc_retval).length > 0 && !isNaN(answer) && answer > 0 ? answer : PARCHMENT;
    }
    return rankColours[rank];
}

// Whether the plugin is there to ask. In the game the call answers; in a
// Flash player on its own, ExternalInterface is not available, or the
// player is told to show the sample (the parameter sample=1, as
// tools/snapshot.ps1 passes it).
var inGame = flash.external.ExternalInterface.available && _root.sample != "1" && _root.sample != "many" &&
             _root.sample != "more";
var lastView = null;
var lastCards = null;
var ticks = 0;
// After a click on an arrow: the view is asked for every frame for a few,
// not at the next third of a second, so the row moves under the hand. The
// plugin publishes at once when an arrow moved the row.
var hurry = 0;
var HURRY_FRAMES = 6;
// The sample's own row (sample=more), where the plugin's is not there to
// ask: its first place, from the parameter `first` and its arrows' clicks.
var sampleFirst = Number(_root.first) > 0 ? Math.floor(Number(_root.first)) : 0;
var samplePointed = false; // the sample's own pointer has been put where it was asked (point=, click=)
var ROW = 10; // the sample's row: core's TurnView::kShown

// A fight of four against three, round 2, the hero's turn, for a player
// with no game behind it.
function sampleView()
{
    // Each combatant once, the current first: the rest of round 2, then
    // round 3's up to the current (core/TurnOrder.h, Upcoming). The Genlock
    // has a talent pending, the Soldier waits, and the Genlock Alpha's walk
    // was cut short (issue 83).
    // 3.1 s left of a bar of 5.5, a turn being 4. (Until issue 50 this was
    // sample=time, and sample=1 a fight of one action and nine meters a turn,
    // with no bar: that clock is gone, and its sample with it.)
    var head = [BAR_VERSION, 1, 2, 257, 1, "14.4", "14.4", "3.1", "5.5", "4.0", "0.0", 2, "1.0", 0];
    if (_root.turn == "ai")
    {
        // Somebody else's turn (the parameter turn=ai): no End, no Delay.
        head[4] = 0;
        head[11] = 0;
    }
    var cards = [
        [257, 0, 0, 65, 0, 1, 1, 2, "Alistair", "gen00fl_alistair", "gui_portrait_09", 90, 0, "0.0"],
        [513, 2, 2, 40, 0, 0, 0, 2, "Genlock", "g", "", 100, 0, "1.6", 0, 617, "ico_shield_bash", "Shield Bash"],
        [258, 0, 0, 0, 1, 0, 1, 2, "Morrigan", "gen00fl_morrigan", "gui_portrait_49", 30, 1],
        [768, 1, 2, 90, 0, 0, 0, 2, "Soldier", "s", "gui_portrait_09", 80, 0, "0.0", 1],
        [514, 2, 3, 100, 0, 0, 0, 2, "Genlock Alpha", "a", "gui_portrait_49", 45, 0, "0.0", 0, -1, "ico_MovetoPoint", "", 1],
        [256, 0, 100, 100, 0, 0, 1, 3, "Warden", "player", "gui_portrait_09", 70, 0],
        [512, 2, 4, 80, 0, 0, 0, 3, "Hurlock Emissary", "e", "gui_portrait_49", 55, 1]
    ];
    if (_root.sample == "many")
    {
        // A village's defence (sample=many): ten in the bar, militia
        // beside the party and walking corpses against them, as Redcliffe's
        // square had them (issue 14); two with a plain attack kept (issue 15).
        cards = [
            [257, 0, 0, 65, 0, 1, 1, 2, "Alistair", "gen00fl_alistair", "gui_portrait_09", 90, 0, "0.0"],
            [256, 0, 100, 100, 0, 0, 1, 2, "Warden", "player", "gui_portrait_09", 70, 0],
            [513, 2, 2, 40, 0, 0, 0, 2, "Walking Corpse", "c", "gui_portrait_49", 100, 0, "0.0"],
            [259, 0, 0, 80, 0, 0, 1, 2, "Sten", "gen00fl_sten", "gui_portrait_09", 60, 0, "1.2", 0, -1, "ic_attack", "Attack"],
            [514, 2, 2, 100, 0, 0, 0, 2, "Walking Corpse", "c", "gui_portrait_49", 100, 0, "0.8", 0, -1, "ic_attack", "Attack"],
            [768, 1, 2, 90, 0, 0, 0, 2, "Militia", "m", "gui_portrait_09", 80, 0],
            [515, 2, 2, 60, 0, 0, 0, 2, "Walking Corpse", "c", "gui_portrait_49", 100, 0],
            [770, 1, 2, 100, 0, 0, 0, 2, "Dwyn", "d", "gui_portrait_09", 80, 0],
            [258, 0, 0, 100, 0, 0, 1, 2, "Morrigan", "gen00fl_morrigan", "gui_portrait_49", 30, 1],
            [516, 2, 2, 100, 0, 0, 0, 3, "Walking Corpse", "c", "gui_portrait_49", 100, 0]
        ];
    }
    if (_root.sample == "more")
    {
        // More than the row holds (sample=more; issue 23): fourteen, nine of
        // them still to come this round, so that at the beginning the row is
        // as wide as it gets (the current card and a round's divider), with
        // an action kept on the card that then stands last, at the shoulder
        // nearest the right arrow. The parameter `first` puts the row
        // further along, as the arrows do.
        cards = [
            [257, 0, 0, 65, 0, 1, 1, 2, "Alistair", "gen00fl_alistair", "gui_portrait_09", 90, 0, "0.0"],
            [513, 2, 2, 40, 0, 0, 0, 2, "Walking Corpse", "c", "gui_portrait_49", 100, 0, "0.0"],
            [256, 0, 100, 100, 0, 0, 1, 2, "Warden", "player", "gui_portrait_09", 70, 0],
            [514, 2, 2, 100, 0, 0, 0, 2, "Walking Corpse", "c", "gui_portrait_49", 100, 0, "0.8", 0, -1, "ic_attack", "Attack"],
            [768, 1, 2, 90, 0, 0, 0, 2, "Militia", "m", "gui_portrait_09", 80, 0],
            [259, 0, 0, 80, 0, 0, 1, 2, "Sten", "gen00fl_sten", "gui_portrait_09", 60, 0, "1.2", 0, -1, "ic_attack", "Attack"],
            [515, 2, 2, 60, 0, 0, 0, 2, "Walking Corpse", "c", "gui_portrait_49", 100, 0],
            [770, 1, 2, 100, 0, 0, 0, 2, "Dwyn", "d", "gui_portrait_09", 80, 0],
            [516, 2, 2, 100, 0, 0, 0, 2, "Walking Corpse", "c", "gui_portrait_49", 100, 0],
            [258, 0, 0, 100, 0, 0, 1, 3, "Morrigan", "gen00fl_morrigan", "gui_portrait_49", 30, 1, "1.6", 0, 10002,
             "ico_wintersgrasp", "Winter's Grasp"],
            [517, 2, 2, 100, 0, 0, 0, 3, "Walking Corpse", "c", "gui_portrait_49", 100, 0],
            [769, 1, 2, 70, 0, 0, 0, 3, "Militia", "m", "gui_portrait_09", 80, 0, "0.6", 0, -1, "ic_attack", "Attack"],
            [518, 2, 3, 100, 0, 0, 0, 3, "Devouring Corpse", "c", "gui_portrait_49", 100, 0],
            [519, 2, 2, 80, 0, 0, 0, 3, "Walking Corpse", "c", "gui_portrait_49", 100, 0]
        ];
    }
    // The row (core/BarWindow.h): how many turns stand before it, how many
    // it shows, how many come after. Only sample=more has more than a row.
    var before = Math.max(0, Math.min(sampleFirst, cards.length - ROW));
    sampleFirst = before;
    var shown = Math.min(ROW, cards.length - before);
    head.push(before, shown, cards.length - before - shown);
    // What the caption says for a while of an action given back (version 10;
    // the parameter notice=1): a spell at a target behind a shut door.
    head.push(_root.notice == "1" ? "A door is in the way: Morrigan's ability is given back" : "");
    // The view's size in pixels (version 14): Ruffle's, which tools/snapshot.ps1
    // gives as width and height, or the stage's.
    head.push(Number(_root.width) > 0 ? Number(_root.width) : STAGE_W,
              Number(_root.height) > 0 ? Number(_root.height) : STAGE_H);
    var text = head.join(FIELD);
    for (var i = 0; i < cards.length; i++)
    {
        text += CARD + cards[i].join(FIELD);
    }
    return text;
}

function ask()
{
    if (!inGame)
    {
        return sampleView();
    }
    var view = flash.external.ExternalInterface.call("TB_GetView");
    return view == undefined || view == null ? "" : String(view);
}

// The view as fields: the head, and a record per card.
function parse(text)
{
    var records = text.split(CARD);
    var head = records[0].split(FIELD);
    var cards = [];
    for (var i = 1; i < records.length; i++)
    {
        var f = records[i].split(FIELD);
        cards.push({id: f[0], side: Number(f[1]), rank: Number(f[2]), health: Number(f[3]),
                    down: f[4] == "1", current: f[5] == "1", yours: f[6] == "1", round: Number(f[7]),
                    name: f[8], tag: f[9], portrait: f[10] == undefined ? "" : f[10],
                    energy: Number(f[11]), mana: f[12] == "1", owed: Number(f[13]), waits: f[14] == "1",
                    icon: f[16] == undefined ? "" : f[16], ability: f[17] == undefined ? "" : f[17],
                    walkCut: f[18] == "1", reserved: f[19] == undefined ? 0 : Number(f[19])});
    }
    // The cards are every turn to come; the row is those the bar shows, a
    // row's worth from `before` on (version 9). The rest are read for what
    // is said of a creature with no card just now.
    // (Version 11, issue 50: the head without the actions left and whether
    // the turn is a bar of time, which it always is.)
    var before = Number(head[14]);
    var shown = Number(head[15]);
    return {version: Number(head[0]), active: head[1] == "1", round: Number(head[2]), current: head[3],
            playerTurn: head[4] == "1", movementLeft: head[5], movementMax: head[6], timeLeft: head[7],
            time: head[8], turn: head[9], paid: Number(head[10]), delay: Number(head[11]),
            rolled: Number(head[12]), paused: head[13] == "1", before: before, shown: shown,
            after: Number(head[16]), notice: head[17] == undefined ? "" : head[17],
            width: Number(head[18]), height: Number(head[19]), cards: cards,
            row: cards.slice(before, before + shown),
            rowText: records.slice(1 + before, 1 + before + shown).join(CARD)};
}

// Text as the game's own movies set it: the fonts they import from the
// game's font library, which this movie imports too. Outside the game those
// are not there, and a font of the system's stands in.
function label(clip, name, depth, x, y, w, h, size, colour, align, title)
{
    clip.createTextField(name, depth, x, y, w, h);
    var field = clip[name];
    field.selectable = false;
    field.embedFonts = inGame;
    var format = new TextFormat();
    format.font = inGame ? (title ? "$TitleFont" : "$BodyFont") : "Georgia";
    format.size = size;
    format.color = colour;
    format.align = align;
    field.setNewTextFormat(format);
    return field;
}

function box(clip, x, y, w, h, fill, alpha)
{
    clip.beginFill(fill, alpha);
    clip.moveTo(x, y);
    clip.lineTo(x + w, y);
    clip.lineTo(x + w, y + h);
    clip.lineTo(x, y + h);
    clip.lineTo(x, y);
    clip.endFill();
}

function outline(clip, x, y, w, h, thickness, colour)
{
    clip.lineStyle(thickness, colour, 100);
    clip.moveTo(x, y);
    clip.lineTo(x + w, y);
    clip.lineTo(x + w, y + h);
    clip.lineTo(x, y + h);
    clip.lineTo(x, y);
    clip.lineStyle();
}

// "Hurlock Emissary" is "HE", "Alistair" "Al": what fits a card with no
// portrait (dev/UI.md).
function initials(name)
{
    var words = name.split(" ");
    if (words.length > 1)
    {
        return (words[0].charAt(0) + words[1].charAt(0)).toUpperCase();
    }
    return name.substr(0, 2);
}

// A card's portrait, a texture's name, or null. The plugin sends one for
// every combatant it could get one for: the engine renders enemies' as it
// renders the party's (core/Portraits.h). Until it has, a party member's is
// found as the game's party bar finds it (partyMember, below).
function portraitOf(card)
{
    if (card.portrait.length > 0)
    {
        return card.portrait;
    }
    return card.side == 0 ? partyMember(card.id).portrait : null;
}

// A texture's URL as the game's own movies make it (portraits.gfx:
// MovieUtils.GetImageUrl): "img://", the name with ".dds" added when it has
// none, and the size wanted. Without the extension the loader finds nothing
// and draws grey (seen in play, 2026-09-30). The game's image loader looks
// the name up among its UI atlases first, then its textures (0x516A20).
// Outside the game, the same art as extracted to PNGs, for a look in a
// Flash player (tools/snapshot.ps1).
function imageUrl(name, width, height)
{
    if (name.indexOf("img://") == 0)
    {
        name = name.substr(6);
    }
    if (!inGame)
    {
        var dot = name.lastIndexOf(".");
        return "../research/portrait_art/png/" + (dot == -1 ? name : name.substr(0, dot)) + ".png";
    }
    if (name.lastIndexOf(".") == -1)
    {
        name += ".dds";
    }
    return "img://" + name + "?Width=" + Math.round(width) + "&Height=" + Math.round(height);
}

// The party bar's backgrounds, a painted orb per character: the frames of
// its Portrait2_back, 1 to 20, chosen by a member's PortraitTint (the
// portraits table's, by tag: Alistair 17, the dog 18, Morrigan 16, the rest
// 1 unless named). The textures are the atlas's levelUp_I158 and every third
// after (patch003's names; the unpatched game's differ).
function backgroundTexture(tint)
{
    return "levelUp_I" + (0x158 + 3 * (tint - 1)).toString(16).toUpperCase();
}

// An enemy's or ally's background: one of the twenty, the same for it every
// time the bar is drawn.
function strangerTint(id)
{
    return (Number(id) * 7) % 20 + 1;
}

// A party member as the game's party bar finds it (portraits.gfx:
// SharedLibrary.Portrait): the members are the data tree's Party.Members.0-3
// and Party.Summons.0-3, each with its ID, its Portrait (an image's name)
// and its PortraitProperties.PortraitTint.
var members = {};
function partyMember(id)
{
    if (members[id] != undefined)
    {
        return members[id];
    }
    var found = {portrait: null, tint: 1};
    if (inGame)
    {
        var groups = ["Party.Members.", "Party.Summons."];
        for (var g = 0; g < groups.length; g++)
        {
            for (var n = 0; n < 4; n++)
            {
                var token = groups[g] + n;
                if (String(flash.external.ExternalInterface.call("GetValue", token + ".ID")) == String(id))
                {
                    var name = flash.external.ExternalInterface.call("GetValue", token + ".Portrait");
                    if (name != null && name != undefined && String(name).length > 0 && String(name).charAt(String(name).length - 1) != "?")
                    {
                        found.portrait = String(name);
                    }
                    var tint = Number(flash.external.ExternalInterface.call("GetValue", token + ".PortraitProperties.PortraitTint"));
                    if (tint >= 1 && tint <= 20)
                    {
                        found.tint = tint;
                    }
                }
            }
        }
    }
    else
    {
        // The sample's: the Warden 1, Alistair 17, Morrigan 16.
        found.tint = id == 257 ? 17 : id == 258 ? 16 : 1;
    }
    if (found.portrait != null || !inGame)
    {
        members[id] = found;
    }
    return found;
}

// A texture into a new clip, placed and sized.
function art(clip, name, depth, x, y, w, h)
{
    var holder = clip.createEmptyMovieClip("art" + depth, depth);
    holder._x = x;
    holder._y = y;
    var image = holder.createEmptyMovieClip("image", 1);
    image.loadMovie(imageUrl(name, w, h));
    if (!inGame)
    {
        // A PNG comes at its own size: scaled to fit once it has loaded.
        holder.onEnterFrame = function()
        {
            if (this.image._width > 0)
            {
                this.image._width = w;
                this.image._height = h;
                delete this.onEnterFrame;
            }
        };
    }
    return holder;
}

// The party bar's arcs are swept by angle about the ring's middle, a frame of its
// animation a percent (portraits.gfx, read 2026-10-10: HealthBar's and ManaBar's
// Progress_mc turn a mask 1.7654 degrees a frame from 1.73, nothing shown at frame
// 1 and all at 100). The cards' were filled by height until then, which is a tenth
// of the arc off at three quarters (the user, of the hero's card beside her
// portrait: "shouldn't the turn based portrait do exactly what the party portrait
// does?"). `side` is 1 for the left arc, health's, and -1 for the right.
var RING_X = 57 * ART;
var RING_Y = 56.8 * ART;
function sweep(arc, clip, name, depth, percent, side)
{
    var frame = Math.round(Math.max(0, Math.min(100, percent)));
    if (frame < 2)
    {
        arc._visible = false;
        return;
    }
    var angle = frame >= 100 ? 180 : 1.73 + 1.7654 * frame;
    var mask = clip.createEmptyMovieClip(name, depth);
    var steps = Math.ceil(angle / 15);
    mask.beginFill(0xFFFFFF, 100);
    mask.moveTo(RING_X, RING_Y);
    for (var i = 0; i <= steps; i++)
    {
        var at = (90 + side * angle * i / steps) * Math.PI / 180;
        mask.lineTo(RING_X + CARD_W * Math.cos(at), RING_Y + CARD_W * Math.sin(at));
    }
    mask.endFill();
    arc.setMask(mask);
}

// What a creature's sustained abilities hold back of its mana or stamina: the party
// bar's mark, as far from the arc's top as that share of it, which is where the
// arc ends when it is full (ManaStaminaBarReserve: the piece Portraits_I48, a
// mage's I4C, 15 by 24, laid on its side and turned about the ring's middle 1.7871
// degrees a frame of 99, its alpha down to half and back in 60 frames).
function reserveMark(clip, depth, card)
{
    var mark = clip.createEmptyMovieClip("reserve", depth);
    mark._x = RING_X;
    mark._y = RING_Y;
    mark._xscale = mark._yscale = 100 * ART;
    var frame = Math.max(1, Math.round(card.reserved / 100 * 99));
    mark._rotation = Math.max(1.8, 1.7871 * frame - 1.85);
    // The piece's own place in the mark: its axes changed over (a quarter turn and a
    // flip), 0.963 along and 0.869 across.
    var flat = mark.createEmptyMovieClip("flat", 1);
    flat._x = -3.45;
    flat._y = -48.2;
    flat._xscale = -96.3;
    flat._yscale = 86.9;
    art(flat, card.mana ? "Portraits_I4C" : "Portraits_I48", 1, 0, 0, 15, 24)._rotation = 90;
    mark.beat = 0;
    mark.onEnterFrame = function()
    {
        this.beat = (this.beat + 1) % 60;
        this._alpha = 100 - 51 * (30 - Math.abs(30 - this.beat)) / 30;
    };
}

function circle(clip, cx, cy, r, fill, alpha)
{
    var k = 0.4142 * r;
    var d = 0.7071 * r;
    clip.beginFill(fill, alpha);
    clip.moveTo(cx + r, cy);
    clip.curveTo(cx + r, cy + k, cx + d, cy + d);
    clip.curveTo(cx + k, cy + r, cx, cy + r);
    clip.curveTo(cx - k, cy + r, cx - d, cy + d);
    clip.curveTo(cx - r, cy + k, cx - r, cy);
    clip.curveTo(cx - r, cy - k, cx - d, cy - d);
    clip.curveTo(cx - k, cy - r, cx, cy - r);
    clip.curveTo(cx + k, cy - r, cx + d, cy - d);
    clip.curveTo(cx + r, cy - k, cx + r, cy);
    clip.endFill();
}

// A side's glow: a disc of one colour, whole to `full` from its centre and
// fading to nothing at `out`, by a radial gradient. A gradient has no steps to
// show as bands, and a shape whose rim has faded to nothing has no rim to be
// jagged.
function sideGlow(clip, cx, cy, full, out, colour, alpha)
{
    var box = {matrixType: "box", x: cx - out, y: cy - out, w: 2 * out, h: 2 * out, r: 0};
    clip.beginGradientFill("radial", [colour, colour, colour], [alpha, alpha, 0],
                           [0, Math.round(255 * full / out), 255], box);
    var k = 0.4142 * out;
    var d = 0.7071 * out;
    clip.moveTo(cx + out, cy);
    clip.curveTo(cx + out, cy + k, cx + d, cy + d);
    clip.curveTo(cx + k, cy + out, cx, cy + out);
    clip.curveTo(cx - k, cy + out, cx - d, cy + d);
    clip.curveTo(cx - out, cy + k, cx - out, cy);
    clip.curveTo(cx - out, cy - k, cx - d, cy - d);
    clip.curveTo(cx - k, cy - out, cx, cy - out);
    clip.curveTo(cx + k, cy - out, cx + d, cy - d);
    clip.curveTo(cx + out, cy - k, cx + out, cy);
    clip.endFill();
}

// The mark at a card's shoulder, top right of its portrait: an icon of the
// game's by its texture's name, with a soft light behind it to lift it off
// the portrait. Of what its creature is in the middle of: a pending talent's
// or spell's own icon, the picture the quickbar shows for it, the game's for
// a pending attack, or the game's for a move where its walk was cut short
// (drawCard). `called` is what the icon is of, in a word: outside the game
// the texture is not there, and a dark square with the word's first letter
// stands in. Nothing for a card with no icon (an ability the game layer
// found none for).
//
// First a number of seconds stood here in a ring drawn by the script; the
// user, 2026-10-02: "crudely drawn", then "what if we used the icon of the
// talent / spell instead of a number? the number doesn't really tell us
// anything", and "no gold ring needed i think, just icon. maybe icon should
// have a slight glowing border". A pending attack had none from play test 28
// ("with four spiders every card had a badge, noise and not news") until
// issue 15.
function shoulderIcon(clip, icon, called)
{
    if (icon.length == 0)
    {
        return;
    }
    // Three quarters of the first size: at 24 it was "too big now" (the user,
    // 2026-10-02).
    var badge = 18;
    var badgeX = CARD_W - badge + 5;
    var badgeY = -5;
    var light = clip.createEmptyMovieClip("shoulderLight", 19);
    for (var layer = 0; layer < 4; layer++)
    {
        roundedBox(light, badgeX - layer * 0.75, badgeY - layer * 0.75, badge + 1.5 * layer, badge + 1.5 * layer,
                   2 + layer, 0xFFE9A8, 16);
    }
    if (inGame)
    {
        art(clip, icon, 20, badgeX, badgeY, badge, badge);
        return;
    }
    var stand = clip.createEmptyMovieClip("shoulderStand", 20);
    roundedBox(stand, badgeX, badgeY, badge, badge, 2, INK, 100);
    var letter = label(clip, "shoulderLetter", 21, badgeX, badgeY, badge, badge, 11, LETTER, "center", true);
    letter.text = called.length > 0 ? called.charAt(0) : "?";
    centre(letter, badgeY, badge);
}

// A medallion's arcs, at a card's size, between its picture and its gold
// ring (depths 6 to 13): the card's, and the sheet's portrait's (drawSheet).
function cardArcs(clip, card)
{
    // Health: the party bar's red arc, swept from the foot to the share left.
    sweep(art(clip, "Portraits_I41", 6, 0, 0, CARD_W, CARD_H), clip, "level", 7, card.health, 1);
    // Mana (a mage's, blue) or stamina (gold): the party bar's right arc, as the
    // party bar draws it (portraits.gfx's ManaBar and ManaStaminaBarReserve): a
    // dark track (Portraits_I58 and I55), the arc swept over it (I52 and I5B), and
    // where sustained abilities hold some of it back, a mark that far from the top.
    art(clip, card.mana ? "Portraits_I58" : "Portraits_I55", 10, 0, 0, CARD_W, CARD_H);
    sweep(art(clip, card.mana ? "Portraits_I52" : "Portraits_I5B", 11, 0, 0, CARD_W, CARD_H), clip, "energyLevel", 12,
          card.energy, -1);
    if (card.reserved > 0)
    {
        reserveMark(clip, 13, card);
    }
}

function drawCard(bar, card, index, x)
{
    var clip = bar.createEmptyMovieClip("card" + index, 100 + index);
    clip._x = x;
    clip._y = TOP;
    clip.id = card.id;
    // Under the pointer: its name, and its rank (a gem of the rank's colour
    // said it until 2026-10-02: "a yellow dot under it I did not
    // understand", play test 29).
    clip.fullName = card.name;
    clip.nameColour = rankColour(card.rank);
    var mid = CARD_W / 2;
    var orb = 74 * ART;
    var orbAt = 20 * ART;
    // Whose side it is on, by a glow behind the medallion: under all of its
    // art, so the gold ring and the arcs are as they were and the colour
    // stands about them (SIDE_GLOW_FULL, above).
    var hue = SIDE_GLOW[card.side];
    if (hue != null && hue != undefined)
    {
        var halo = clip.createEmptyMovieClip("side", 0);
        sideGlow(halo, mid, CARD_H / 2, SIDE_GLOW_FULL, SIDE_GLOW_OUT, hue, SIDE_GLOW_ALPHA);
    }
    art(clip, "Portraits_IC2", 1, 0, 0, CARD_W, CARD_H);
    // The current turn's: the party bar's own glow (SelectedPlayer), at the
    // frame's own size as the party bar has it, over the backplate's rim and
    // under the ring, so its circle hugs the medallion; the card is the
    // bigger for it (CURRENT_SCALE). Drawn a quarter larger behind the
    // backplate, the portrait sat small inside it (the user, 2026-09-30).
    if (card.current)
    {
        art(clip, "Portraits_I60", 2, 0, 0, CARD_W, CARD_H);
    }
    var tint = card.side == 0 ? partyMember(card.id).tint : strangerTint(card.id);
    art(clip, backgroundTexture(tint), 3, orbAt, orbAt, orb, orb);
    var portrait = portraitOf(card);
    if (portrait != null)
    {
        // Round, as the party bar shows it.
        var picture = art(clip, portrait, 4, 22 * ART, orbAt, 72 * ART, 72 * ART);
        var round = clip.createEmptyMovieClip("round", 5);
        circle(round, mid, orbAt + orb / 2, orb / 2, 0xFFFFFF, 100);
        picture.setMask(round);
    }
    else
    {
        var text = label(clip, "initials", 5, 0, mid - 13, CARD_W, 26, 17, PARCHMENT, "center", true);
        text.text = initials(card.name);
    }
    cardArcs(clip, card);
    art(clip, "Portraits_I3C", 16, 0, 0, CARD_W, CARD_H);
    // No rank gem at the foot: a dot of the game's rank colour (yellow, a
    // lieutenant's) asked what it was of the tester and of the user, who
    // took it out (2026-10-02: "let's remove the dot. later we'll add a card
    // on hover that shows stats of actor"). The caption under the pointer
    // still says the rank, and that card is the creature's sheet (issue 112;
    // drawSheet).
    // No arrow under the party's cards: until issue 25 a card the player
    // commands had the game's gold arrow (the inventory's sort button's,
    // inventory_I2F1) pointing up at it from under the ring. The party's
    // mark is its glow now, as the other sides' is (SIDE_GLOW).
    if (card.owed > 0)
    {
        // An action of its creature's is pending (core: Charge), and lands
        // on its next turn: said in words under the pointer, and by its icon
        // at the card's shoulder (shoulderIcon), a talent's or a spell's own
        // or the game's for an attack.
        clip.fullName = pendingWords(card);
        shoulderIcon(clip, card.icon, card.ability);
    }
    else if (card.walkCut)
    {
        // Nothing pending, and the meters stopped its creature's walk in its
        // last turn: somebody on its way somewhere, said the same way with
        // the game's icon for a move (issue 83; the user, 2026-10-09: "if out
        // of time when moving should show moving icon top right of portrait,
        // as we do attack etc."). With an action pending too the card shows
        // that: it is what lands.
        clip.fullName = walkWords(card);
        shoulderIcon(clip, card.icon, "Move");
    }
    if (card.waits)
    {
        // It has put its turn off (Delay) and waits for it at the round's
        // end: said under its card, the floaty over it being gone with the
        // camera in the frame it was shown (play test 28).
        // Close under the ring, where the party's arrow stood until issue 25.
        var waits = label(clip, "waits", 22, -10, CARD_H + 4, CARD_W + 20, 16, 11, PARCHMENT, "center", false);
        waits.text = tr("waits");
        clip.fullName = card.name + " waits: its turn comes at the round's end";
    }
    if (card.down)
    {
        clip._alpha = 40;
    }
    if (card.current)
    {
        clip._xscale = CURRENT_SCALE;
        clip._yscale = CURRENT_SCALE;
        clip._y = TOP - CARD_H * (CURRENT_SCALE - 100) / 200; // centred on the others
    }
    clip.onRelease = function()
    {
        // The sound of choosing a portrait in the party bar (issue 62; the
        // user, 2026-10-08: "There's a sound when swapping between party
        // portraits. We should play that sound when selecting turn-based
        // portraits").
        if (inGame)
        {
            fscommand("PlayGUISound", SELECT_CHARACTER + " Click");
        }
        fscommand("TB_Focus", String(this.id));
    };
    // Under the pointer its creature's sheet too (issue 112; drawSheet), as
    // the caption says its name.
    clip.tint = tint;
    clip.portrait = portrait;
    clip.card = card;
    clip.onRollOver = function()
    {
        _root.hovered = this.fullName;
        _root.hoveredColour = this.nameColour;
        caption();
        inspect(this);
    };
    clip.onRollOut = function()
    {
        _root.hovered = "";
        caption();
        inspect(null);
    };
    clip.onDragOut = clip.onRollOut;
    return clip;
}

// Between rounds: the game's gold rule, fading at its end (PopupLayer_I4D),
// stood on end twice from the middle, and the next round's number in the
// party bar's small gold ring (Portraits_IF1) there.
function drawDivider(bar, round, index, x)
{
    var clip = bar.createEmptyMovieClip("divider" + index, 300 + index);
    clip._x = x;
    clip._y = TOP;
    var badge = 30;
    var reach = CARD_H / 2 + 4;
    var down = art(clip, "PopupLayer_I4D", 1, DIVIDER / 2 + 1.5, CARD_H / 2, reach, 3);
    down._rotation = 90;
    var up = art(clip, "PopupLayer_I4D", 2, DIVIDER / 2 - 1.5, CARD_H / 2, reach, 3);
    up._rotation = -90;
    var disc = clip.createEmptyMovieClip("disc", 3);
    circle(disc, DIVIDER / 2, CARD_H / 2, badge / 2 - 3, INK, 90);
    art(clip, "Portraits_IF1", 4, (DIVIDER - badge) / 2, (CARD_H - badge) / 2, badge, badge);
    var text = label(clip, "round", 5, 0, 0, DIVIDER, badge, 14, LETTER, "center", true);
    text.text = String(round);
    centre(text, (CARD_H - badge) / 2, badge);
}

// End and Delay: the inventory's leather button, a word on it, a command
// to the plugin on release. Delay stands over End while the turn may be
// put off to the round's end (nothing of it spent, once a round, someone
// standing after it): `y` is the button's top.
function drawButton(bar, name, depth, word, command, x, y, live)
{
    var clip = bar.createEmptyMovieClip(name, depth);
    clip._x = x;
    clip._y = y;
    clip.command = command;
    var faces = ["inventory_I2EC", "inventory_I2EE", "inventory_I2F4"];
    for (var i = 0; i < faces.length; i++)
    {
        art(clip, faces[i], 1 + i, 0, 0, END_W, END_H);
    }
    clip.face = function(n)
    {
        for (var f = 0; f < 3; f++)
        {
            this["art" + (1 + f)]._visible = f == n;
        }
    };
    clip.face(0);
    var text = label(clip, "caption", 5, 0, 0, END_W, END_H, 15, LETTER, "center", true);
    text.text = word;
    centreWord(text, 0, END_H);
    if (!live)
    {
        // Not to be had now: greyed, in its place. It still takes the click,
        // which would otherwise be an order in the world behind it.
        clip._alpha = 35;
        clip.useHandCursor = false;
        clip.onRelease = function()
        {
        };
        return;
    }
    clip.onRollOver = function()
    {
        this.face(1);
    };
    clip.onRollOut = function()
    {
        this.face(0);
    };
    clip.onDragOut = clip.onRollOut;
    clip.onPress = function()
    {
        this.face(2);
    };
    clip.onRelease = function()
    {
        this.face(1);
        if (inGame)
        {
            fscommand("PlayGUISound", BUTTON_CLICK + " Click");
        }
        fscommand(this.command, "");
    };
}

// How wide the row's cards are, laid out: a gap between two, the current
// card larger, a divider where the round changes.
function rowWidth(state)
{
    var x = 0;
    var round = state.round;
    for (var i = 0; i < state.row.length; i++)
    {
        if (state.row[i].round != round)
        {
            x += DIVIDER + GAP;
            round = state.row[i].round;
        }
        x += CARD_W + GAP + (state.row[i].current ? CARD_W * (CURRENT_SCALE - 100) / 100 : 0);
    }
    return x - GAP;
}

// And the widest a row of so many can be: with the current card and one
// round's divider (each fighter is in the list once, so the round changes
// once at most).
function trackWidth(shown)
{
    return shown * CARD_W + CARD_W * (CURRENT_SCALE - 100) / 100 + DIVIDER + shown * GAP;
}

// An arrow at an end of the row, to later turns or to earlier ones: `x` is
// where its gold begins, `count` how many turns lie that way. A click asks
// the plugin to move the row (TB_Scroll, 1 or -1: how far a click goes is
// core's, BarWindow::kStep); under the pointer the game's own glowing
// outline shows over it, and the caption says how many more there are.
// The art is not what the hand meets: a texture's whole 40 x 40 would take
// the clicks of the card and the buttons beside it, so a box about the gold
// does, and nothing wider. The box is filled too faintly to see, one part
// in a hundred: a Flash player lets a fill of none take the mouse, and
// whether the game's Scaleform does has not been seen.
function drawArrow(bar, later, x, count)
{
    var look = ARROWS[later ? 1 : 0];
    var clip = bar.createEmptyMovieClip(later ? "later" : "earlier", later ? 511 : 510);
    clip._x = x - look.left;
    clip._y = TOP + CARD_H / 2 - look.top - ARROW_H / 2;
    art(clip, look.art, 1, 0, 0, ARROW_BOX, ARROW_BOX);
    art(clip, look.lit, 2, 0, 0, ARROW_BOX, ARROW_BOX)._visible = false;
    var hand = bar.createEmptyMovieClip(later ? "laterHand" : "earlierHand", later ? 513 : 512);
    // Three pixels short of the buttons and of the track on either side.
    box(hand, later ? x - 3 : x - 5, clip._y + look.top - 1, ARROW_W + 8, ARROW_H + 2, 0xFFFFFF, 1);
    hand.arrow = clip;
    hand.step = later ? 1 : -1;
    hand.words = later ? (count == 1 ? tr("1 turn after these") : trf("{0} turns after these", count))
                       : (count == 1 ? tr("1 turn before these") : trf("{0} turns before these", count));
    hand.onRollOver = function()
    {
        this.arrow.art2._visible = true;
        _root.hovered = this.words;
        _root.hoveredColour = undefined;
        caption();
    };
    hand.onRollOut = function()
    {
        this.arrow.art2._visible = false;
        this.arrow.art1._x = 0;
        this.arrow.art1._y = 0;
        _root.hovered = "";
        caption();
    };
    hand.onDragOut = hand.onRollOut;
    hand.onPress = function()
    {
        // Pressed, the game's own moves a pixel down and right.
        this.arrow.art1._x = 1;
        this.arrow.art1._y = 1;
    };
    hand.onRelease = function()
    {
        this.arrow.art1._x = 0;
        this.arrow.art1._y = 0;
        if (inGame)
        {
            // The game's own click of the arrows that page through its book
            // screens (issue 62; the user, 2026-10-08: "there should be a nice
            // metal clinking sound that is used in the game when clicking
            // through menus"): SharedLibrary.CharSelect's previous and next
            // buttons have SoundEvents.ST_BOOK_ARROW_CLICK, 100, and
            // Behaviour.PushButton plays it as the click acts, through
            // ExternalCommands.PlayGUISound(type, "Click"), which is this.
            fscommand("PlayGUISound", BOOK_ARROW_CLICK + " Click");
            fscommand("TB_Scroll", String(this.step));
        }
        else
        {
            sampleFirst = Math.max(0, sampleFirst + this.step);
        }
        hurry = HURRY_FRAMES;
    };
}

// The cards, the dividers and the button, laid out left to right and
// centred on the stage.
// By the game's view in pixels as the engine has it, which comes with the bar's view
// (version 14, issue 118). The stage is laid over the view whole and centred
// (showAll), at the scale that fits it, as the preview places its points
// (drawPreview); where the view is taller than 16:9 its top is above the stage's.
// Until issue 118 the movie measured the view itself: Stage.height in showAll, the
// view's height in stage units, then in noScale, its height in pixels, the scale
// being their ratio. With the stage found at noScale both were pixels, and on a
// 5120 x 2160 monitor the bar was drawn three times its size and 670 units above the
// top of the view, with its caption, while the path's label, scaled by the same
// number, stood three times its size at the cursor (a player's report on Nexus).
function measureView(width, height)
{
    // Native NoScale + TL layout: Paragon scales the entire stage uniformly via UiScale,
    // so 1 stage unit = 1 logical UI pixel with (0, 0) at top-left and (w, h) at bottom-right.
    // Keep `barScale` fixed at `LOOK` so the turn order bar, tooltips, and character sheet
    // scale 1:1 with the game's native HUD across every UI scale setting.
    Stage.scaleMode = "noScale";
    Stage.align = "TL";
    var w = Stage.width > 0 ? Stage.width : (width > 0 ? width : STAGE_W);
    var h = Stage.height > 0 ? Stage.height : (height > 0 ? height : STAGE_H);
    barScale = LOOK;
    barTop = BAR_PIXELS;
    barRight = w - MINIMAP_PIXELS;
    viewPixel = 1;
    viewRight = w;
    viewBottom = h;
}

function build(state)
{
    // At every build, which a new size of the view brings (draw): a window resized or
    // a mode changed in a fight lays the bar out again.
    measureView(state.width, state.height);
    // A card taken from under the pointer has no roll-out: its name stayed
    // in the caption through a whole turn (play test 30).
    _root.hovered = "";
    _root.bar.removeMovieClip();
    var bar = _root.createEmptyMovieClip("bar", 10);
    // With more fighting than the row holds, the row has a track as wide as
    // a row can be (its cards, the current one's size, one round's
    // divider), and stands in the middle of it. The arrows and the buttons
    // go by the track: as the row is moved the current card and the divider
    // come and go, a row is 61 narrower without them, and by its own width
    // the arrow moved 30 from under the pointer at a click. And an arrow
    // that is hidden for the moment keeps its place, so nothing else moves
    // as it comes and goes, as Delay's place is kept (play test 28).
    var cardsWide = rowWidth(state);
    var scrolls = state.before + state.after > 0;
    var width = scrolls ? trackWidth(state.shown) : cardsWide;
    var x = Math.round((width - cardsWide) / 2);
    var round = state.round;
    for (var i = 0; i < state.row.length; i++)
    {
        var card = state.row[i];
        if (card.round != round)
        {
            drawDivider(bar, card.round, i, x);
            x += DIVIDER + GAP;
            round = card.round;
        }
        drawCard(bar, card, i, x);
        x += CARD_W + GAP + (card.current ? CARD_W * (CURRENT_SCALE - 100) / 100 : 0);
    }
    if (scrolls)
    {
        // Level with the cards' middle, which is below the shoulder where a
        // pending action's icon stands on the last card, and clear of it.
        if (state.before > 0)
        {
            drawArrow(bar, false, -ARROW_GAP - ARROW_W, state.before);
        }
        if (state.after > 0)
        {
            drawArrow(bar, true, width + ARROW_GAP, state.after);
        }
    }
    // The medallions are centred on the screen whether End is there or not;
    // End stands after them on the player's turn (the user: End made part of
    // the strip shifted its centring).
    if (state.playerTurn)
    {
        // Where Delay is offered the two stand one over the other about the
        // medallions' middle through the whole turn, Delay greyed once it
        // is not to be had: End dropped to the middle as Delay went, and a
        // click where it had been missed it (play test 28).
        // Delay above, End below (the user, 2026-10-03, issue 9: "Maybe
        // the delay button should be on top of the end button"): End is
        // pressed nearly every turn and the lower place is the nearer to
        // the battlefield; Delay, to be had only before anything is spent,
        // is the turn's first choice.
        // About the portraits' middle, at their own size, with the same room above
        // Delay, between the two and under End (the user, 2026-10-10: "make the 2 end
        // buttons vertically aligned w/ the portraits", "should be space x above
        // button, x below button, x between buttons", and, of a build that had made
        // them smaller to fit a card's height: "did i fucking tell you to do that?").
        // The room is measured within the current card's height, the tallest thing in
        // the row: within a plain card's 60 two buttons leave 2 for three rooms. By
        // what of their art shows (BUTTON_SHOWS). Until then the two were set by the
        // 30 units the art is drawn in and stood higher than the portraits.
        var shows = END_H * BUTTON_SHOWS;
        var room = (CARD_H * CURRENT_SCALE / 100 - 2 * shows) / 3;
        var middle = TOP + CARD_H / 2;
        var offered = state.delay == 1 || state.delay == 2;
        // Clear of the last card's shoulder, where a pending ability's icon
        // stands: it lay against End's edge (play test 29). With arrows,
        // clear of the right one, shown or not.
        var buttonsAt = width + (scrolls ? ARROW_GAP + ARROW_W + ARROW_CLEAR : 2 * GAP + 10);
        // End over Delay's shadow, which reaches under End's face: a click there is End's.
        if (offered)
        {
            drawButton(bar, "delay", 500, tr("Delay"), "TB_Delay", buttonsAt, middle - room / 2 - shows, state.delay == 1);
        }
        drawButton(bar, "endTurn", 501, tr("End"), "TB_EndTurn", buttonsAt,
                   offered ? middle + room / 2 : middle - shows / 2, true);
    }
    // Centred across the logical UI stage [0, viewRight], and clamped between the left party
    // portraits and the right minimap so the row scales 1:1 with UiScale and only shrinks when
    // a wide row (e.g. 10 portraits + buttons) would actually collide with either edge.
    var reach = width + (scrolls ? ARROW_GAP + ARROW_W + ARROW_CLEAR : 2 * GAP + 10) + END_W;
    var leftMargin = 115;
    var maxRowW = Math.max(200, barRight - leftMargin);
    var rowScale = Math.min(barScale, maxRowW / Math.max(1, reach));
    bar._xscale = 100 * rowScale;
    bar._yscale = 100 * rowScale;
    bar._x = Math.round(Math.max(leftMargin, Math.min((viewRight - width * rowScale) / 2, barRight - reach * rowScale)));
    bar._y = Math.round(barTop);
    // Behind the medallions alone, a translucent black panel, square with
    // rounded corners and edges that fade out (the user: no tapering ends,
    // as the top menu's bar had); a small one of the same under the
    // medallions' middle for the caption. End and Delay stand outside it:
    // taken in, the panel grew and shrank as they came and went with the
    // player's turns (the user, 2026-10-02: "background only covers the
    // portraits").
    // (The game's own "Paused", written across the top of the screen behind
    // the bar, is hidden by the plugin through a fight: src/game/Bar.cpp.
    // The plate was solid black over it while paused, for a day.)
    // The arrows stand on it, which makes them part of the strip: with them
    // it is the track's width and their two places, so it does not change
    // as the row is moved.
    var rim = scrolls ? ARROW_GAP + ARROW_W + 6 : 16;
    panel(bar.createEmptyMovieClip("plate", 3), -rim, TOP - 14, width + 2 * rim, CARD_H + 34, 10);
    // On the player's turn: the bar of its time, and the caption under it.
    var captionTop = TOP + CARD_H + 20;
    var barMiddle = width / 2;
    if (state.playerTurn)
    {
        // Clear of "waits" under a card and of the current card's frame:
        // eight pixels higher the tip of the arrow the party's cards then
        // had lay on the bar's left end (seen in play, 2026-10-02; the
        // arrow is gone since issue 25, the place kept).
        captionTop += 8;
        // Centred under the medallions, as the strip is on the screen. For
        // an evening it began under the current card, the first (play test
        // 31: with nine cards it lay under cards three to six); the user,
        // 2026-10-02: "time bar and text below isn't horizontally centered".
        buildTime(bar, barMiddle, captionTop);
        captionTop += TIME_H + 8;
    }
    var strip = bar.createEmptyMovieClip("strip", 4);
    strip.top = captionTop;
    strip.middle = barMiddle;
    panel(strip.createEmptyMovieClip("plate", 1), barMiddle - CAPTION_W / 2, captionTop, CAPTION_W, CAPTION_H, 8);
    var text = label(strip, "text", 2, barMiddle - CAPTION_W / 2, captionTop, CAPTION_W, CAPTION_H, 14, PARCHMENT,
                     "center", false);
    strip._visible = false;
    pointedAgain(bar, state);
}

// A card under the pointer as the bar is built again (a blow on anyone in the
// row changes its cards) stays under it: its new card is told so, and its
// name and sheet stay up. With no roll-out from a card taken away, they had
// stayed up for a whole turn (play test 30); with nothing more, they went at
// every blow while the pointer stayed.
function pointedAgain(bar, state)
{
    if (inspected == null)
    {
        return;
    }
    var id = inspectedId;
    for (var i = 0; i < state.row.length; i++)
    {
        var card = bar["card" + i];
        if (card.id == id && card.hitTest(_root._xmouse, _root._ymouse, true))
        {
            card.onRollOver();
            return;
        }
    }
    inspect(null);
}

// A turn's bar of time, the mod's own, under the medallions on the player's
// turn. It is made of the game's experience bar's art (its dark
// ground, CharacterRecord_I114, and its gold fill, _I117, a strip stretched
// from the left; quickbar.gfx, read 2026-10-02), a fifth wider and half as
// tall again, with a tick of its own at every second and a longer one where
// a turn's own seconds end, past which the bar is what rolled over and
// Combat Tactics'. What the order under the cursor would cost is shaded on
// it: the part of the gold it would spend pale, all that is left red when
// it does not fit and would land on the next turn.
//
// For half a day (2026-10-02) this was drawn on the game's experience bar
// itself, which the plugin filled; the user, having seen it: "the action
// bar seems to replace the experience bar? that's confusing. we should have
// it separate."
var TIME_W = 300;
var TIME_H = 12;
var TIME_INSET = 1.5; // the ground's frame, inside which the fill lies
function fillRect(clip, x, y, w, h, colour, alpha)
{
    if (!(w > 0) || !(h > 0))
    {
        return;
    }
    clip.beginFill(colour, alpha);
    clip.moveTo(x, y);
    clip.lineTo(x + w, y);
    clip.lineTo(x + w, y + h);
    clip.lineTo(x, y + h);
    clip.lineTo(x, y);
    clip.endFill();
}

function buildTime(bar, middle, top)
{
    var clip = bar.createEmptyMovieClip("time", 6);
    clip._x = Math.round(middle - TIME_W / 2);
    clip._y = top;
    if (inGame)
    {
        art(clip, "CharacterRecord_I114", 1, 0, 0, TIME_W, TIME_H);
        art(clip, "CharacterRecord_I117", 2, TIME_INSET, TIME_INSET, TIME_W - 2 * TIME_INSET,
            TIME_H - 2 * TIME_INSET);
    }
    else
    {
        // Outside the game its art is not there: plain rectangles stand in.
        clip.createEmptyMovieClip("plain", 2);
    }
    clip.createEmptyMovieClip("mark", 3);
    clip.createEmptyMovieClip("ticks", 4);
    // Under the rest: a gold glow about the bar's bonus seconds, past a
    // turn's own (Combat Tactics' and what rolled over).
    clip.createEmptyMovieClip("bonus", 0);
}

function drawTime(state)
{
    var clip = _root.bar.time;
    if (clip == undefined)
    {
        return;
    }
    var whole = Number(state.time);
    var left = Math.min(whole, Math.max(0, Number(state.timeLeft)));
    clip._visible = whole > 0;
    if (!(whole > 0))
    {
        return;
    }
    var inner = TIME_W - 2 * TIME_INSET;
    var tall = TIME_H - 2 * TIME_INSET;
    var share = left / whole;
    if (inGame)
    {
        clip.art2._visible = share > 0.002;
        clip.art2._xscale = Math.max(0.2, share * 100);
    }
    else
    {
        clip.plain.clear();
        fillRect(clip.plain, 0, 0, TIME_W, TIME_H, INK, 100);
        fillRect(clip.plain, TIME_INSET, TIME_INSET, inner * share, tall, 0xD9A441, 100);
    }
    clip.mark.clear();
    if (timeCost > 0 && left > 0)
    {
        var from = timeSpills ? 0 : Math.max(0, left - timeCost) / whole;
        fillRect(clip.mark, TIME_INSET + inner * from, TIME_INSET, inner * (share - from), tall,
                 timeSpills ? 0xD8402A : 0xFFFFFF, timeSpills ? 70 : 62);
    }
    clip.ticks.clear();
    for (var second = 1; second < whole - 0.05; second++)
    {
        fillRect(clip.ticks, TIME_INSET + inner * second / whole - 0.75, TIME_INSET, 1.5, tall, INK, 85);
    }
    // The seconds past a turn's own glow gold about their edge, as a pending
    // action's icon does: bonus time. A white mark stood there before, which
    // the user found unclear: "we already have segments that show where 4s
    // is. if we want to show clearly it's bonus, we can make the bonus part
    // glow gold edge or something" (2026-10-02).
    clip.bonus.clear();
    var turn = Number(state.turn);
    if (turn > 0 && whole > turn + 0.05)
    {
        var from = TIME_INSET + inner * turn / whole;
        for (var layer = 1; layer <= 4; layer++)
        {
            roundedBox(clip.bonus, from - layer * 0.5, -layer, TIME_W - from + layer * 1.5, TIME_H + 2 * layer,
                       2 + layer, 0xF0C850, 22);
        }
    }
}

// What a pending action's badge says under the pointer, and the caption over
// its creature: when it lands. ("An action lands in 1.2 s of its time" took
// a second read: play test 28.)
function pendingWords(card)
{
    var what = card.ability.length > 0 ? card.ability : (card.icon.length > 0 ? tr("an ability") : tr("an attack"));
    return trf("{0}: {1} lands {2} s into its next turn", card.name, what, tenths(card.owed));
}

// And what a walk cut short's says, on its card: in the words that floated
// over its creature as it was stopped ("Out of movement"), and what of it is
// still so.
function walkWords(card)
{
    return trf("{0}: out of movement, its walk cut short", card.name);
}

var timeCost = 0;
var timeSpills = false;
var timeOver = "0"; // the creature the cursor is over, by its id (the preview's)
var timeState = null;

// A translucent black panel with rounded corners, its edges fading out: a
// rounded rectangle a little smaller each layer, the layers' black adding
// up towards the middle, so the rim is feathered, not a line.
var PANEL_ALPHA = 7; // each layer's black, percent
var PANEL_LAYERS = 9;
function panel(clip, x, y, w, h, radius)
{
    for (var i = 0; i < PANEL_LAYERS; i++)
    {
        var inset = i * 1.2;
        roundedBox(clip, x + inset, y + inset, w - 2 * inset, h - 2 * inset, Math.max(2, radius - inset), 0x000000,
                   PANEL_ALPHA);
    }
}

function roundedBox(clip, x, y, w, h, r, fill, alpha)
{
    clip.beginFill(fill, alpha);
    clip.moveTo(x + r, y);
    clip.lineTo(x + w - r, y);
    clip.curveTo(x + w, y, x + w, y + r);
    clip.lineTo(x + w, y + h - r);
    clip.curveTo(x + w, y + h, x + w - r, y + h);
    clip.lineTo(x + r, y + h);
    clip.curveTo(x, y + h, x, y + h - r);
    clip.lineTo(x, y + r);
    clip.curveTo(x, y, x + r, y);
    clip.endFill();
}

// A number of seconds or meters with one decimal, always: "2.0", not "2".
function tenths(value)
{
    var whole = Math.round(Number(value) * 10);
    return Math.floor(whole / 10) + "." + (whole % 10);
}

// The caption under the bar: a card's name while the pointer is on it,
// otherwise on the player's turn the movement left, and nothing else (the
// user: not the round, not the name, not "action ready", which nearly
// always is, the turn ending once the action is spent).
var captionText = "";
function caption()
{
    var strip = _root.bar.strip;
    var pointed = _root.hovered != undefined && _root.hovered.length > 0;
    var line = pointed ? _root.hovered : captionText;
    strip.text.text = line;
    // After the text, as the preview's plate sets its own, which was seen so
    // in play.
    strip.text.textColor = pointed ? (_root.hoveredColour != undefined ? _root.hoveredColour : PARCHMENT)
                                   : (captionNotice ? LETTER : PARCHMENT);
    var w = Math.max(CAPTION_W, strip.text.textWidth + 44);
    strip.plate.removeMovieClip();
    panel(strip.createEmptyMovieClip("plate", 1), strip.middle - w / 2, strip.top, w, CAPTION_H, 8);
    strip.text._x = strip.middle - w / 2;
    strip.text._width = w;
    centre(strip.text, strip.top, CAPTION_H);
    strip._visible = line.length > 0;
}

// A field's text centred up and down in a band, by its line: GFx puts a
// line at the field's top, two pixels in. The round's number sat centred in
// its ring this way in play; raised by the letters' measure it sat high
// (the user, 2026-09-30).
function centre(field, top, height)
{
    field._height = field.textHeight + 4;
    field._y = top + (height - field.textHeight) / 2 - 2;
}

// A word centred on a button by its letters, not its line: End sat low on
// its button by the line in play (the user, 2026-09-30, twice), the game's
// title font leaving a deep descent under the baseline. The caps' middle is
// taken at two fifths of the ascent above the baseline; without the font's
// extent, the line raised by a sixth of its height.
function centreWord(field, top, height)
{
    field._height = field.textHeight + 4;
    var extent = field.getNewTextFormat().getTextExtent(field.text);
    if (extent != undefined && extent.ascent > 0)
    {
        field._y = top + height / 2 - 2 - extent.ascent * 0.8;
        return;
    }
    field._y = top + (height - field.textHeight) / 2 - 2 - field.textHeight / 6;
}

// On the player's turn, the time left of its bar (core: TurnBudget) and how
// far it would walk; nothing on anyone else's.
// The creature under the cursor has an action pending: when it lands, in
// its own time (the same words as its card's, under the pointer).
function pendingOf(state)
{
    if (timeOver == "0" || timeOver == undefined)
    {
        return "";
    }
    for (var i = 0; i < state.cards.length; i++)
    {
        var card = state.cards[i];
        if (card.id == timeOver && card.owed > 0)
        {
            return pendingWords(card);
        }
    }
    return "";
}

// The caption's words: that the player has the game paused, on anyone's
// turn (the pause key pauses; nothing else on the screen said so: play test
// 29), else what the turn has left.
// Before either, for as long as the plugin sends it: that an order of a
// party member's came to nothing and is given back, and why (issue 21; the
// words are core's, GivenBack.h). In the game's gold, as the same words
// over the character are, so that it does not read as the turn's count; and
// before what the order under the cursor would cost, since the cursor is
// still on the target the order was for.
var captionNotice = false;
function words(state)
{
    captionNotice = state.notice.length > 0;
    if (captionNotice)
    {
        return state.notice;
    }
    return state.paused ? tr("Paused: Space runs the game again") : describe(state);
}

function describe(state)
{
    if (!state.playerTurn)
    {
        return "";
    }
    var pending = pendingOf(state);
    // What the cursor is on would cost, when the preview says; else what is
    // left.
    if (timeCost > 0)
    {
        var after = Math.max(0, Number(state.timeLeft) - timeCost);
        // The cost alone: with the creature's pending action after it the
        // line was two thoughts and a third of the screen wide (play test
        // 28). That is said when no order is priced.
        return timeSpills ? trf("Costs {0} s: lands next turn", tenths(timeCost))
                          : trf("Costs {0} s, leaving {1} s", tenths(timeCost), tenths(after));
    }
    if (pending.length > 0)
    {
        return pending;
    }
    // Nothing left. With an action of its own pending, its walk is under way
    // and the turn about to pass: no word. Else the turn waits, and says
    // what can still be done: with 0.01 s left the bar stood dark and silent
    // for half a minute (play test 29).
    if (!(Number(state.timeLeft) > 0))
    {
        for (var mine = 0; mine < state.cards.length; mine++)
        {
            if (state.cards[mine].current && state.cards[mine].owed > 0)
            {
                return "";
            }
        }
        return tr("No time left: an action begun now lands next turn");
    }
    // A turn that began by paying for an action begun the turn before says
    // so, while nothing else has been spent.
    var paid = state.paid > 0 && Math.abs(Number(state.time) - state.paid - Number(state.timeLeft)) < 0.05;
    // And one longer than a turn by what rolled over says that, while it is
    // whole: a turn ended early gave the next 5.0 s with no word of why
    // (play test 28).
    var saved = state.rolled > 0 && Math.abs(Number(state.time) - Number(state.timeLeft)) < 0.05;
    // The note stands with the seconds it is about, before the walk (the
    // user, 2026-10-03, of "4.3 s left, 20.9 m to walk (0.3 s saved from last
    // turn)": 'Should say "4.3 s left (0.3 s rollover); 20.9 m to walk"').
    var note = paid ? trf("{0} s paid for last turn's action", tenths(state.paid))
                    : saved ? trf("{0} s rollover", tenths(state.rolled)) : "";
    return note.length > 0 ? trf("{0} s left ({1}); {2} m to walk", state.timeLeft, note, state.movementLeft)
                           : trf("{0} s left, {1} m to walk", state.timeLeft, state.movementLeft);
}

// Outside the game: a dark, uneven backdrop like a scene's, so the bar's
// translucent black can be judged in a snapshot.
function drawBackdrop()
{
    if (inGame || _root.backdrop != undefined)
    {
        return;
    }
    var backdrop = _root.createEmptyMovieClip("backdrop", 1);
    var matrix = {matrixType: "box", x: 0, y: 0, w: Stage.width, h: 300, r: Math.PI / 3};
    backdrop.beginGradientFill("linear", [0x5A4A3A, 0x2A3444, 0x6A5A40], [100, 100, 100], [0, 128, 255], matrix);
    backdrop.moveTo(0, 0);
    backdrop.lineTo(Stage.width, 0);
    backdrop.lineTo(Stage.width, 300);
    backdrop.lineTo(0, 300);
    backdrop.lineTo(0, 0);
    backdrop.endFill();
}

function draw(view)
{
    drawBackdrop();
    if (view == lastView)
    {
        return;
    }
    lastView = view;
    var state = view == "" ? null : parse(view);
    if (state == null || state.version != BAR_VERSION || !state.active)
    {
        _root.bar.removeMovieClip();
        lastCards = null;
        timeState = null;
        if (inspected != null)
        {
            inspect(null);
        }
        // The cards and their images are gone: the plugin may release the
        // portraits it rendered for them (core/Portraits.h).
        if (inGame)
        {
            fscommand("TB_Cleared", "");
        }
        return;
    }
    // Laid out by the view's size, which the engine has whenever it draws the
    // world: until it is said, nothing to lay out by.
    if (!(state.width > 0 && state.height > 0))
    {
        return;
    }
    // Rebuilt when the row's cards change, or whose turn it is, or whether
    // Delay is to be had (it goes as soon as anything of the turn is spent),
    // or which arrows there are and what they count, or the view's size. Not
    // for a card the row does not show: every turn to come is in the string,
    // and a blow on one out of sight would load the row's portraits again.
    var cards = state.rowText + (state.playerTurn ? "+" : "-") + state.delay + state.round + "<" + state.before +
                ">" + state.after + "@" + state.width + "x" + state.height;
    if (cards != lastCards)
    {
        lastCards = cards;
        build(state);
    }
    timeState = state;
    drawTime(state);
    captionText = words(state);
    caption();
}

// The movement preview (dev/UI.md, "The movement preview"): on the player's
// turn, the path to the ground under the cursor, gold as far as the movement
// left reaches and red beyond, a ring on the ground where the movement runs
// out and where the path ends, and its length over the end. The plugin gives
// the path's points where they are on the screen (TB_GetPreview, one string:
// src/core/Preview.h), in pixels of the game's view, and the view's size
// with them: the stage is laid over the view whole and centred (showAll),
// so a pixel is a stage point by one scale and an offset (seen so in play).
// Asked every frame, since the points move with the camera.
var PREVIEW_VERSION = 5;
// The stage as tools/movie.py makes it (tools/test_movie.py holds the two
// equal). Not Stage.width and Stage.height: in the game Stage.height is the
// view's height in stage units, not the stage's (800 for a 1600 x 1000 view,
// where the stage is 720), and by it the line was drawn 49 pixels low at
// every point (the fifteenth play test, 2026-10-01). The bar, by its cards'
// place in the same picture, lies where showAll puts this stage: scaled by
// one number, centred.
var STAGE_W = 1280;
var STAGE_H = 720;
var lastPreview = null;

// For a player with no game behind it: a walk round a corner, a third of it
// past the movement left.
function samplePreview()
{
    // Too far, which shows the most: in reach the line ends in the game's
    // own marker, which is the world's and not this movie's to draw.
    // And what the order would cost of the bar, and that it fits.
    var head = [PREVIEW_VERSION, STAGE_W, STAGE_H, 2, "13.6", "6.5", 1, "1.9", 0, 513].join(FIELD);
    var reach = [300, 262, 470, 250, 560, 214, 640, 200].join(FIELD);
    var beyond = [640, 200, 720, 186, 800, 204, 900, 196].join(FIELD);
    return head + CARD + reach + CARD + beyond + CARD + sampleRing(640, 200, 15).join(FIELD) + CARD +
           sampleRing(900, 196, 26).join(FIELD);
}

// A ring on the ground as the camera sees it: flattened.
function sampleRing(x, y, radius)
{
    var points = [];
    for (var i = 0; i < 16; i++)
    {
        var angle = i * Math.PI / 8;
        // To the east first, then the north, which is up the screen.
        points.push(Math.round(x + Math.cos(angle) * radius), Math.round(y - Math.sin(angle) * radius * 0.42));
    }
    return points;
}

function askPreview()
{
    if (!inGame)
    {
        return samplePreview();
    }
    var preview = flash.external.ExternalInterface.call("TB_GetPreview");
    return preview == undefined || preview == null ? "" : String(preview);
}

// A record's numbers as stage points.
function previewPoints(record, scale, offsetX, offsetY)
{
    var points = [];
    if (record == undefined || record.length == 0)
    {
        return points;
    }
    var f = record.split(FIELD);
    for (var i = 0; i + 1 < f.length; i += 2)
    {
        points.push({x: (Number(f[i]) - offsetX) / scale, y: (Number(f[i + 1]) - offsetY) / scale});
    }
    return points;
}

// The line's look (the user, 2026-10-01: "a glowing golden line that fits
// the game UI"). GFx 3 has no filters for shapes, so the glow is the line
// drawn again and again, wide and faint to narrow and bright: a soft halo
// in the colour, the colour itself, and a pale thread of light down its
// middle, as the bar's gold rings have. Smoothed, since a path's corners
// are the pathfinder's, not a walk's: a few pixels at each corner only, so
// the line stays on the route.
//
// The gold is the selection ring's, the circle round the character whose
// turn it is, which the line starts from (the user, 2026-10-01, of a line
// in the movement marker's colours, white at its heart: "it still looks
// kind of yellowish rather than the same gold as the circle around the
// character selected"). Measured in the game's own picture (play test 16,
// the ring under Lyna): its body 0xE9BA5F to 0xEBC67C, its dim side
// 0xC48840 to 0xCF9B52, its highlights 0xFEEFA2; the line beside it read
// 0xCBB475, paler and greener, its near-white heart being half its width.
// The ring's art (vfx_selparty.dds) is a deeper orange-gold still, 0xAA7423
// with highlights 0xCEA24A, lit by the scene. So: an orange-gold body a
// little richer than the ring reads in play, since a thin line takes more
// of the ground's colour than a wide ring; a thin pale-gold highlight, not
// white; an orange glow. The red is the same made red.
var MARKER_HALO = 0xD98C28;
var MARKER_EDGE = 0xEFB045;
var MARKER_HEART = 0xFFEBA2;
var RED_HALO = 0xFF3A14;
var RED_EDGE = 0xD8402C;
var RED_HEART = 0xFFE6DA;
// Each pass: width in stage pixels, which colour (0 shadow, 1 halo, 2 the
// edge, 3 the heart), alpha.
var GLOW = [[9, 0, 14], [24, 1, 5], [17, 1, 8], [11.5, 1, 13], [7.5, 1, 24], [4.8, 2, 100], [1.5, 3, 80]];

// A path through its points, its corners rounded a little. Closed, it is a
// ring: curved from the middle of each side to the middle of the next, all
// the way round.
var CORNER = 7; // stage pixels of a corner that are rounded
var CLEAR = 14; // stage pixels the line ends short of the cursor: half its widest glow, and two
function tracePath(clip, points, closed)
{
    var n = points.length;
    if (closed)
    {
        var from = points[n - 1];
        clip.moveTo((from.x + points[0].x) / 2, (from.y + points[0].y) / 2);
        for (var i = 0; i < n; i++)
        {
            var next = points[(i + 1) % n];
            clip.curveTo(points[i].x, points[i].y, (points[i].x + next.x) / 2, (points[i].y + next.y) / 2);
        }
        return;
    }
    // The route itself, straight from point to point, and only its
    // corners rounded, within CORNER pixels of each: curved from middle to
    // middle, a long step's corner was drawn a meter inside the route, as
    // if the walk cut through what it goes round (the user, 2026-10-01:
    // "does a path represent a path that the character will actually
    // take? If not, it might be misleading").
    clip.moveTo(points[0].x, points[0].y);
    for (var j = 1; j < n - 1; j++)
    {
        var a = points[j - 1];
        var b = points[j];
        var c = points[j + 1];
        var before = Math.sqrt((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y));
        var after = Math.sqrt((c.x - b.x) * (c.x - b.x) + (c.y - b.y) * (c.y - b.y));
        var r = Math.min(CORNER, Math.min(before, after) / 2);
        if (!(r > 0.5))
        {
            clip.lineTo(b.x, b.y);
            continue;
        }
        clip.lineTo(b.x + (a.x - b.x) * r / before, b.y + (a.y - b.y) * r / before);
        clip.curveTo(b.x, b.y, b.x + (c.x - b.x) * r / after, b.y + (c.y - b.y) * r / after);
    }
    clip.lineTo(points[n - 1].x, points[n - 1].y);
}

// A line ended `by` pixels short of its last point: its glow is as wide as
// it is long, and nothing of the movie's is to lie on the cursor's own
// pixel (drawPreview has why). The last steps go if they are shorter.
function shortened(points, by)
{
    var out = points.slice();
    while (out.length >= 2)
    {
        var a = out[out.length - 2];
        var b = out[out.length - 1];
        var step = Math.sqrt((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y));
        if (step > by)
        {
            out[out.length - 1] = {x: b.x + (a.x - b.x) * by / step, y: b.y + (a.y - b.y) * by / step};
            return out;
        }
        by -= step;
        out.pop();
    }
    return out;
}

// `thin` for a ring: the same glow at about half the width.
function glow(clip, points, red, closed, thin)
{
    if (points.length < (closed ? 3 : 2))
    {
        return;
    }
    var colours = red ? [INK, RED_HALO, RED_EDGE, RED_HEART] : [INK, MARKER_HALO, MARKER_EDGE, MARKER_HEART];
    for (var p = 0; p < GLOW.length; p++)
    {
        clip.lineStyle(GLOW[p][0] * (thin ? 0.6 : 1), colours[GLOW[p][1]], GLOW[p][2]);
        tracePath(clip, points, closed);
    }
}

// The length, on a small dark plate as the bar's caption is, so it reads
// on any ground.
function previewLabel(clip, text, colour, at)
{
    // A clip of its own at the path's end, the bar's size whatever the resolution.
    var tag = clip.tag;
    var field = tag.length;
    field.text = text;
    field.textColor = colour;
    var w = field.textWidth + 18;
    var h = 22;
    var x = -w / 2;
    var y = -44;
    tag.clear();
    tag.lineStyle(undefined);
    // Two soft layers, not the bar's nine: at this size those showed as
    // rings inside one another (the sixteenth play test's pictures).
    roundedBox(tag, x - 1, y - 1, w + 2, h + 2, 9, 0x000000, 28);
    roundedBox(tag, x, y, w, h, 8, 0x000000, 46);
    field._x = x;
    field._width = w;
    centre(field, y, h);
    tag._x = at.x;
    tag._y = at.y;
    tag._xscale = tag._yscale = 100 * barScale;
    tag._visible = true;
}

function drawPreview(text)
{
    if (text == lastPreview)
    {
        return;
    }
    lastPreview = text;
    var clip = _root.preview;
    if (clip == undefined)
    {
        // Under the bar, over the sample's backdrop.
        clip = _root.createEmptyMovieClip("preview", 5);
        label(clip.createEmptyMovieClip("tag", 2), "length", 1, 0, 0, 160, 24, 15, LETTER, "center", false);
        // Not there for the mouse. The preview's end is under the cursor,
        // and the game asks its interface first whether the mouse is over a
        // movie's shape: if so the cursor has no ground and a click is the
        // interface's. With the end drawn on the cursor's pixel the preview
        // blinked and eight clicks of eight to move were lost (the
        // sixteenth play test, 2026-10-01; the cause read by lib-agent from
        // the mode's pick, 0x0070EAA0). hitTestDisable is Scaleform's own,
        // an extension, which the game's movies turn on as here.
        _global.gfxExtensions = true;
        clip.hitTestDisable = true;
        clip.tag.hitTestDisable = true;
        clip.tag.length.hitTestDisable = true;
    }
    clip.clear();
    clip.tag._visible = false;
    var records = text.split(CARD);
    var head = records[0].split(FIELD);
    var viewW = Number(head[1]);
    var viewH = Number(head[2]);
    // What the order under the cursor would cost of the bar of time, shown
    // on the bar (drawTime) and said in the caption.
    var cost = Number(head[0]) == PREVIEW_VERSION && Number(head[7]) > 0 ? Number(head[7]) : 0;
    var spills = head[8] == "1";
    // And the creature the cursor is over (version 5), for its pending action.
    var over = Number(head[0]) == PREVIEW_VERSION && head[9] != undefined ? head[9] : "0";
    if (cost != timeCost || spills != timeSpills || over != timeOver)
    {
        timeCost = cost;
        timeSpills = spills;
        timeOver = over;
        if (timeState != null)
        {
            drawTime(timeState);
            captionText = words(timeState);
            caption();
        }
    }
    if (Number(head[0]) != PREVIEW_VERSION || head[3] == "0" || head[3] == undefined || !(viewW > 0) ||
        !(viewH > 0))
    {
        return;
    }
    // In NoScale + TL mode, logical UI pixels map 1:1 to stage coordinates.
    var scale = 1;
    var offsetX = 0;
    var offsetY = 0;
    var reach = previewPoints(records[1], scale, offsetX, offsetY);
    var beyond = previewPoints(records[2], scale, offsetX, offsetY);
    // The rings lie on the ground, as the game's own selection ring does:
    // the plugin gives each as its points on the screen.
    var stopRing = previewPoints(records[3], scale, offsetX, offsetY);
    var endRing = previewPoints(records[4], scale, offsetX, offsetY);
    var tooFar = head[3] == "2";
    var end = beyond.length > 0 ? beyond[beyond.length - 1] : reach[reach.length - 1];
    // The line stops short of its end, which is the cursor's pixel: the
    // clip is not there for the mouse (above), and if that did not hold in
    // some build of the game, a shape on that pixel would take the cursor's
    // ground again. The game's marker lies there in reach, a ring round it
    // too far, and the plate above it.
    if (tooFar)
    {
        beyond = shortened(beyond, CLEAR);
    }
    else
    {
        reach = shortened(reach, CLEAR);
    }
    // The line is the movie's unless the path is marked in the world, on
    // the ground (the head's last field): then only the length is drawn.
    if (head[6] != "0")
    {
        // Red under gold, so the gold's glow lies over where they meet.
        glow(clip, beyond, true, false, false);
        glow(clip, reach, false, false, false);
        if (tooFar)
        {
            glow(clip, endRing, true, true, true);
            glow(clip, stopRing, false, true, true);
        }
        else
        {
            // In reach the end is the game's own movement marker, which
            // the plugin places in the world, on the ground; a ring comes
            // for the end only if that could not be placed.
            glow(clip, endRing, false, true, true);
        }
    }
    if (end != undefined)
    {
        var plate = tooFar ? trf("{0} m of {1}", head[4], head[5]) : trf("{0} m", head[4]);
        if (!tooFar && cost > 0)
        {
            plate += spills ? trf(", {0} s: next turn", tenths(cost)) : trf(", {0} s", tenths(cost));
        }
        previewLabel(clip, plate, tooFar ? RED_HEART : LETTER, end);
    }
}

// A portrait put up large, for a tester (the turnbased_portrait tool's
// `show`, issue 32; src/core/Portraits.h, EncodeShow): the one who frames the
// portraits cannot see them, and every appearance the game has is to be
// looked at in the game's own frame, a fight on or not (the user, 2026-10-04:
// "we can enumerate all the creatures in the game, test portraits, see which
// ones need special handling"). The plugin gives one string (TB_GetShow):
// the version, a serial, the texture's name and two lines. On the left of
// the screen, clear of the party's portraits and under the bar: the picture
// in a card's own medallion four times a card's size, so that a bad framing
// is plain in a screenshot; beside it the render as it is, square, at its
// own 146 pixels, which shows what the round frame hides; under that the
// medallion at a card's size, as the bar shows it; and the two lines under
// all three, what it is (the appearance's number and label, and what framed
// it: its own row of the framing table, or its kind's default) and the
// camera. Not there for the mouse, as the preview is not: a click through it
// is the world's.
//
// When the string changes the old picture is dropped, the new one drawn, and
// the plugin told the serial now on the screen (TB_ShowCleared): it releases
// a renderer only once the picture made by it is gone from here, as with
// the cards at a fight's end.
var SHOW_VERSION = 1;
var SHOW_X = 150;
var SHOW_Y = 176;
var SHOW_BIG = 240;
var SHOW_RAW = 146;
var SHOW_PAD = 16;
var lastShow = null;

// Outside the game (the parameter show=1): a dragonling's, with the words its
// row of the framing table gives it and a picture of the sample's standing in.
function sampleShow()
{
    if (_root.show != "1")
    {
        return "";
    }
    return [SHOW_VERSION, 1, "gui_portrait_49", "64 Dragonling: its own row",
            "0.90 m, pitch 0.0, rotation 35.0, -0.50 aside, 0.45 up; 0.47 m across; feet to head 1.43 m"].join(FIELD);
}

function askShow()
{
    if (!inGame)
    {
        return sampleShow();
    }
    var show = flash.external.ExternalInterface.call("TB_GetShow");
    return show == undefined || show == null ? "" : String(show);
}

// A card's medallion at any size: the party bar's backplate, a painted
// background, the picture masked round, and the gold ring (drawCard's own
// stack, without what a fight adds to it). The picture is asked for at the
// size it is drawn, not a card's made larger.
function medallion(clip, depth, x, y, size, texture, tint)
{
    var holder = clip.createEmptyMovieClip("medallion" + depth, depth);
    holder._x = x;
    holder._y = y;
    var unit = size / 114;
    var orb = 74 * unit;
    var orbAt = 20 * unit;
    art(holder, "Portraits_IC2", 1, 0, 0, size, size);
    art(holder, backgroundTexture(tint == undefined ? 1 : tint), 3, orbAt, orbAt, orb, orb);
    if (texture != null && texture.length > 0)
    {
        var picture = art(holder, texture, 4, 22 * unit, orbAt, 72 * unit, 72 * unit);
        var round = holder.createEmptyMovieClip("round", 5);
        circle(round, size / 2, orbAt + orb / 2, orb / 2, 0xFFFFFF, 100);
        picture.setMask(round);
    }
    art(holder, "Portraits_I3C", 16, 0, 0, size, size);
    return holder;
}

function drawShow(text)
{
    if (text == lastShow)
    {
        return;
    }
    lastShow = text;
    _root.showcase.removeMovieClip();
    var f = text.split(FIELD);
    if (text == "" || Number(f[0]) != SHOW_VERSION)
    {
        return;
    }
    var texture = f[2] == undefined ? "" : f[2];
    var title = f[3] == undefined ? "" : f[3];
    if (texture.length > 0 || title.length > 0)
    {
        var clip = _root.createEmptyMovieClip("showcase", 20);
        clip._x = SHOW_X;
        clip._y = SHOW_Y;
        var wide = SHOW_PAD * 3 + SHOW_BIG + SHOW_RAW;
        var linesAt = SHOW_PAD + SHOW_BIG + 8;
        panel(clip.createEmptyMovieClip("plate", 1), 0, 0, wide, linesAt + 24 + 38 + SHOW_PAD, 10);
        medallion(clip, 2, SHOW_PAD, SHOW_PAD, SHOW_BIG, texture);
        var rawAt = SHOW_PAD * 2 + SHOW_BIG;
        if (texture.length > 0)
        {
            art(clip, texture, 3, rawAt, SHOW_PAD, SHOW_RAW, SHOW_RAW);
            outline(clip.createEmptyMovieClip("edge", 4), rawAt, SHOW_PAD, SHOW_RAW, SHOW_RAW, 1, GOLD);
        }
        medallion(clip, 5, rawAt + (SHOW_RAW - CARD_W) / 2, SHOW_PAD + SHOW_RAW + 20, CARD_W, texture);
        var what = label(clip, "what", 6, SHOW_PAD, linesAt, wide - 2 * SHOW_PAD, 24, 16, LETTER, "center", true);
        what.text = title;
        var how = label(clip, "how", 7, SHOW_PAD, linesAt + 24, wide - 2 * SHOW_PAD, 38, 12, PARCHMENT, "center", false);
        how.multiline = true;
        how.wordWrap = true;
        how.text = f[4] == undefined ? "" : f[4];
        _global.gfxExtensions = true;
        clip.hitTestDisable = true;
        what.hitTestDisable = true;
        how.hitTestDisable = true;
    }
    if (inGame)
    {
        fscommand("TB_ShowCleared", f[1]);
    }
}

// A creature's sheet, under its card while the pointer is on it (issue 112;
// src/core/Sheet.h). The user, 2026-10-13: its portrait where the item card
// has its icon, without the arcs, its name, level, class and
// specialisations, its attributes, what it strikes with, what it stands
// behind and its resistances; and "we can re-use the item inspection card".
// Its box is the one the game shows a party member's lines in as the pointer
// is on its portrait (the user, of the item card's frame with thorns at the
// corners: "the fancy box gets stretched weirdly. how about we use the same
// box as the party portrait stats hover, the one w/ rounded corners"): the
// tooltips' TooltipBackground (tooltips.gfx, read with FFDec, 2026-10-13).
// Its words are the record's light gold, a raise in its green and a fall in
// its red (ColorDefines), and a rule of the same gold between parts.
//
// The plugin reads the sheet when told whose card the pointer is on
// (TB_Inspect) and again four times a second while it stays, and answers it
// as one string (TB_GetSheet): the head (version, id, name, level), the
// classes (name and icon, each), then a record a section (title, how many
// rows stand in its left column, then label, value and tone each row).
// Everything but the section titles is the game's own words, its tables'
// and its talk table's. Not there for the mouse, as the preview is not.
var SHEET_VERSION = 1;
var SHEET_W = 360;
var SHEET_PAD = 18; // inside the box's glow and corners
var SHEET_GAP = 18; // between the columns
var SHEET_ROW = 15;
var SHEET_PORTRAIT = 64;
var SHEET_ICON = 20;
var SHEET_EVERY = 3; // frames between askings while the pointer stays
var SHEET_TEXT = 0xCEB874; // ColorDefines.TEXT_DEFAULT_LIGHT, the item card's words
var SHEET_TITLE = 0xFBFBC9; // the item card's name, measured in the game's frame
var SHEET_TONES = [SHEET_TEXT, 0x55FF22, 0xCC0000]; // plain, ITEM_TEXT_GREEN_ON_DARK, ITEM_TEXT_RED_ON_DARK
// The tooltips' box (TooltipBackground: the texture Tooltips_I26, 80 x 72,
// stretched by its sprite's scaling grid, x 24.5 to 56.5 and y 24.25 to
// 48.75) is a rounded black at 80%, 9 pixels in from the texture's edge with
// corners of 13, and outside it a pale glow (247, 243, 181) fading from 22% to
// nothing over those 9 pixels, as measured in the texture, 2026-10-13. Drawn
// so, one shape, a pixel of the screen a pixel of the texture at the bar's
// size (1 / LOOK) as the game draws its own: the texture stretched by masks
// over nine parts, as the grid has it, left lines where the parts met at a
// fraction of a pixel, a gap lighter and an overlap darker through the
// translucent black. (The item card's frame came first, ItemExamine_I46 by
// its own grid; its middle is two pixels of the texture, and stretched it
// made a black band across the top and seams down the sides.)
var BOX_UNIT = 1 / LOOK;
var BOX_INSET = 9;
var BOX_RADIUS = 13;
var BOX_GLOW = 0xF7F3B5;
var BOX_GLOW_ALPHAS = [22, 18, 13, 10, 7, 5, 3.5, 2, 1]; // outward from the black, a pixel each
var inspected = null; // the card under the pointer
// And whose it is, and its picture: a card's clip is gone once the bar is
// built again, and what it held with it.
var inspectedId = "";
var inspectedPortrait = null;
var sheetAsk = 0;
var lastSheet = null;
var sheetDepth = 0;

function inspect(card)
{
    // The same creature's new card, its picture the same: the sheet up stays.
    var same = card != null && card.id == inspectedId && card.portrait == inspectedPortrait;
    inspected = card;
    inspectedId = card == null ? "" : card.id;
    inspectedPortrait = card == null ? null : card.portrait;
    if (same)
    {
        return;
    }
    lastSheet = null;
    sheetAsk = 0;
    _root.sheet.removeMovieClip();
    if (inGame)
    {
        fscommand("TB_Inspect", card == null ? "" : String(card.id));
    }
}

// Outside the game: Alistair's (the sample's 257) and, for any other card, a
// genlock's, whose class is no ability.
function sampleSheet(id)
{
    var head = [SHEET_VERSION, id, "Alistair", "Level 12"];
    var stats = ["Stats", 2, "Health", "166 / 254", 0, "Stamina", "112 / 125", 0];
    var classes = ["Warrior", "classico_warrior", "Templar", "classico_templar"];
    var offense = ["Offense", 4, "Damage (main hand)", "14.2", 1, "Critical chance", "5.30%", 0,
                   "Armor penetration", "6", 0, "Attack", "78", 0];
    var defense = ["Defense", 2, "Armor", "17", 1, "Defense", "41", 0];
    var resistances = ["Resistances", 2, "Mental resistance check", "44", 0, "Physical resistance check", "58", 0,
                       "Fire resistance", "10%", 1, "Cold resistance", "0%", 0, "Electrical resistance", "0%", 0,
                       "Nature resistance", "0%", 0, "Spirit resistance", "-5%", 2];
    var attributes = ["Attributes", 3, "Strength", "32", 1, "Dexterity", "16", 0, "Magic", "11", 2, "Constitution", "20", 0,
                      "Cunning", "12", 0, "Willpower", "14", 0];
    if (id != 257)
    {
        head = [SHEET_VERSION, id, "Genlock", "Level 9"];
        stats = ["Stats", 2, "Health", "64 / 160", 0, "Stamina", "80 / 80", 0];
        classes = ["Agile Monster", ""];
        attributes = ["Attributes", 3, "Strength", "20", 0, "Dexterity", "24", 0, "Magic", "10", 0, "Constitution", "18", 0,
                      "Cunning", "12", 0, "Willpower", "10", 0];
        offense = ["Offense", 4, "Damage (main hand)", "7.5", 0, "Critical chance", "3.10%", 0,
                   "Armor penetration", "4", 0, "Attack", "62", 0, "Damage (offhand)", "6.0", 0,
                   "Critical chance", "2.60%", 0, "Armor penetration", "3", 0];
        defense = ["Defense", 2, "Armor", "9", 0, "Defense", "30", 2];
    }
    return [head.join(FIELD), classes.join(FIELD), stats.join(FIELD), attributes.join(FIELD), offense.join(FIELD),
            defense.join(FIELD), resistances.join(FIELD)].join(CARD);
}

function askSheet()
{
    if (!inGame)
    {
        return sampleSheet(inspectedId);
    }
    var sheet = flash.external.ExternalInterface.call("TB_GetSheet");
    return sheet == undefined || sheet == null ? "" : String(sheet);
}

// Every frame: while a card is under the pointer, its sheet asked for every
// few frames, and drawn when it changed.
function followSheet()
{
    if (inspected == null || sheetAsk-- > 0)
    {
        return;
    }
    sheetAsk = SHEET_EVERY;
    drawSheet(askSheet());
}

// The tooltips' box at any size, its glow within it: w by h.
function tooltipBox(clip, w, h)
{
    var u = BOX_UNIT;
    var inset = BOX_INSET * u;
    for (var k = 0; k < BOX_GLOW_ALPHAS.length; k++)
    {
        var out = (k + 0.5) * u;
        clip.lineStyle(u, BOX_GLOW, BOX_GLOW_ALPHAS[k]);
        roundedBox(clip, inset - out, inset - out, w - 2 * (inset - out), h - 2 * (inset - out), BOX_RADIUS * u + out,
                   0x000000, 0);
    }
    clip.lineStyle();
    roundedBox(clip, inset, inset, w - 2 * inset, h - 2 * inset, BOX_RADIUS * u, 0x000000, 80);
}

function sheetText(clip, x, y, w, h, size, colour, align, title, text)
{
    var field = label(clip, "text" + sheetDepth, 100 + sheetDepth, x, y, w, h, size, colour, align, title);
    sheetDepth++;
    field.text = text;
    field.hitTestDisable = true;
    return field;
}

// The classes, each its icon and its name, along from `x`, onto another line
// where the next does not fit: where the next line would begin.
function sheetClasses(clip, record, x, y, right)
{
    var f = record == undefined ? [] : record.split(FIELD);
    var at = x;
    for (var i = 0; i + 1 < f.length; i += 2)
    {
        var field = sheetText(clip, 0, 0, 200, SHEET_ICON, 12, SHEET_TEXT, "left", false, f[i]);
        var wide = (f[i + 1].length > 0 ? SHEET_ICON + 4 : 0) + field.textWidth + 6;
        if (at > x && at + wide > right)
        {
            at = x;
            y += SHEET_ICON + 4;
        }
        if (f[i + 1].length > 0)
        {
            art(clip, f[i + 1], 100 + sheetDepth, at, y, SHEET_ICON, SHEET_ICON);
            sheetDepth++;
            at += SHEET_ICON + 4;
        }
        field._x = at;
        field._width = field.textWidth + 6;
        centre(field, y, SHEET_ICON);
        at += field.textWidth + 14;
    }
    return f.length >= 2 ? y + SHEET_ICON : y;
}

// A part of the sheet: a rule, its title, and its rows in two columns, each
// its words on the left and its value on the right. The left column is as
// wide as its widest row needs, at least half: a critical chance for each
// hand ("3.10% / 2.60%") lay over its words in half. Where the next begins.
function sheetSection(clip, f, y)
{
    var inner = SHEET_W - 2 * SHEET_PAD;
    clip.rules.lineStyle(1, SHEET_TEXT, 60);
    clip.rules.moveTo(SHEET_PAD, y);
    clip.rules.lineTo(SHEET_W - SHEET_PAD, y);
    sheetText(clip, SHEET_PAD, y + 4, inner, 20, 14, SHEET_TITLE, "left", true, f[0]);
    y += 25;
    var left = Number(f[1]);
    var count = Math.floor((f.length - 2) / 3);
    var rows = [];
    var leftWide = (inner - SHEET_GAP) / 2;
    for (var i = 0; i < count; i++)
    {
        var right = i >= left;
        var at = y + (right ? i - left : i) * SHEET_ROW;
        var tone = SHEET_TONES[Number(f[4 + 3 * i])];
        var words = sheetText(clip, 0, at, inner, SHEET_ROW + 3, 11, SHEET_TEXT, "left", false, f[2 + 3 * i]);
        var value = sheetText(clip, 0, at, inner, SHEET_ROW + 3, 11, tone == undefined ? SHEET_TEXT : tone, "right",
                              false, f[3 + 3 * i]);
        rows.push({right: right, words: words, value: value});
        if (!right)
        {
            leftWide = Math.max(leftWide, words.textWidth + value.textWidth + 16);
        }
    }
    for (var r = 0; r < rows.length; r++)
    {
        var x = SHEET_PAD + (rows[r].right ? leftWide + SHEET_GAP : 0);
        var wide = rows[r].right ? inner - leftWide - SHEET_GAP : leftWide;
        rows[r].words._x = rows[r].value._x = x;
        rows[r].words._width = rows[r].value._width = wide;
    }
    return y + Math.max(left, count - left) * SHEET_ROW + 8;
}

// Where the game anchors its fixed tooltip, the party portrait's lines
// (tooltips.gfx, read 2026-10-13: Tooltips.UpdateFixedTooltip): its bottom
// right corner on FixedTooltipAnchor_mc, which stands 5 pixels in from the
// view's bottom right (1019, 763 of a 1024 x 768 stage, kept to the bottom
// right by its AlignedLayout), and 48 pixels higher where the quickbar
// reaches under a box that wide (GUI.QuickbarXMax, in the view's pixels).
var SHEET_CORNER = 5;
var SHEET_ABOVE_QUICKBAR = 48;
function sheetCorner(wide)
{
    var x = viewRight - SHEET_CORNER * viewPixel;
    var y = viewBottom - SHEET_CORNER * viewPixel;
    if (inGame)
    {
        var reach = Number(flash.external.ExternalInterface.call("GetValue", "GUI.QuickbarXMax"));
        if (reach > (x - wide) / viewPixel)
        {
            y -= SHEET_ABOVE_QUICKBAR * viewPixel;
        }
    }
    return {x: x, y: y};
}

function drawSheet(text)
{
    if (text == lastSheet)
    {
        return;
    }
    lastSheet = text;
    _root.sheet.removeMovieClip();
    var records = text.split(CARD);
    var head = records[0].split(FIELD);
    if (inspected == null || Number(head[0]) != SHEET_VERSION || head[1] != String(inspectedId))
    {
        return;
    }
    var clip = _root.createEmptyMovieClip("sheet", 15);
    clip.createEmptyMovieClip("rules", 50);
    sheetDepth = 0;
    // The head: the card's medallion with its arcs, where the item card has
    // its icon (without them at first, as the user asked; then, 2026-10-13:
    // "let's have the portrait show health / stamina levels as well, right
    // now they're empty"), and beside it the name in its rank's colour, the
    // level and the classes.
    var portrait = medallion(clip, 40, SHEET_PAD, SHEET_PAD, CARD_W, inspected.portrait, inspected.tint);
    cardArcs(portrait, inspected.card);
    portrait._xscale = portrait._yscale = 100 * SHEET_PORTRAIT / CARD_W;
    var x = SHEET_PAD + SHEET_PORTRAIT + 12;
    var right = SHEET_W - SHEET_PAD;
    sheetText(clip, x, SHEET_PAD - 2, right - x, 26, 18, inspected.nameColour, "left", true, head[2]);
    sheetText(clip, x, SHEET_PAD + 22, right - x, 18, 12, SHEET_TEXT, "left", false, head[3]);
    var y = sheetClasses(clip, records[1], x, SHEET_PAD + 42, right);
    y = Math.max(y, SHEET_PAD + SHEET_PORTRAIT) + 10;
    for (var r = 2; r < records.length; r++)
    {
        y = sheetSection(clip, records[r].split(FIELD), y);
    }
    var high = y + SHEET_PAD;
    tooltipBox(clip.createEmptyMovieClip("frame", 1), SHEET_W, high);
    // In the screen's bottom right corner, where the game shows a party
    // member's few lines as the pointer is on its portrait (the user,
    // 2026-10-13: "bottom right ... as that's where party member details
    // are"), at the bar's size whatever the resolution, as the game's own
    // interface is.
    clip._xscale = clip._yscale = 100 * barScale;
    var place = sheetCorner(SHEET_W * barScale);
    clip._x = Math.round(place.x - SHEET_W * barScale);
    clip._y = Math.round(place.y - high * barScale);
    _global.gfxExtensions = true;
    clip.hitTestDisable = true;
}

Stage.scaleMode = "noScale";
Stage.align = "TL";
_root.onEnterFrame = function()
{
    // Three times a second is enough to follow a turn; the plugin's view is
    // at most a tenth of a second old anyway. After a click on an arrow,
    // every frame for a few: the row is moved by the plugin's next frame.
    if (hurry > 0)
    {
        hurry--;
        draw(ask());
    }
    else if (ticks++ % 10 == 0)
    {
        draw(ask());
        drawShow(askShow());
    }
    // Outside the game, for a picture with no hand to move the mouse
    // (tools/snapshot.ps1 -Set): point=later or point=earlier puts the
    // pointer on that arrow, click=later or click=earlier clicks it once,
    // and point=card4 puts the pointer on the row's fifth card, for what the
    // caption says of it.
    if (!inGame && !samplePointed && ticks >= 20)
    {
        samplePointed = true;
        var named = _root.click != undefined ? _root.click : _root.point;
        var pointed = _root.bar[named + "Hand"] != undefined ? _root.bar[named + "Hand"] : _root.bar[named];
        if (pointed != undefined)
        {
            pointed.onRollOver();
            if (_root.click != undefined)
            {
                pointed.onPress();
                pointed.onRelease();
            }
        }
    }
    drawPreview(askPreview());
    followSheet();
};
draw(ask());
drawShow(askShow());
