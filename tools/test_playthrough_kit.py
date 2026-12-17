"""Offline protocol and gameplay tests. Run python3 -m unittest discover -s tools."""
import json
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import Mock, call, patch

if __package__:
    from . import playthrough_kit as kit
else:
    import playthrough_kit as kit


class KitTests(unittest.TestCase):
    identity = dict(race=kit.Race.ELF, class_=kit.Class.ROGUE, background=kit.Background.CITY,
                    gender=kit.Gender.FEMALE)

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.game = kit.ParagonClient(port=17842, out_dir=self.root)

    def test_surface_matches_registration(self):
        source = (kit.ROOT / "crates/paragon-engine/src/remote.rs").read_text()
        self.assertEqual(set(kit.METHODS), set(re.findall(r'with_method_main\("paragon/(\w+)"', source)))
        with patch.object(kit.bridge, "rpc") as rpc:
            for method in kit.METHODS:
                params = self.identity if method == "chargen_create" else {}
                getattr(self.game, method)(**params)
                self.assertEqual(rpc.call_args.args[0], "paragon/" + method)
            self.game.pin("camp", travel=True)
            self.assertEqual(rpc.call_args.args[1], {"pin": "camp", "travel": True})
            self.game.stop()
            self.assertEqual(rpc.call_count, len(kit.METHODS) + 1)
            self.game.gui(action="invoke", method="Refresh")
            self.assertEqual(rpc.call_args.args[1]["method"], "Refresh")

    def test_checkpoint_during_final_death_animation(self):
        game = self.game
        game.wait_settle = Mock(return_value={"mode": "combat", "area": "tower"})
        fallen = dict(is_party_member=True, active=True, alive=False)
        actors = [fallen, dict(fallen, alive=True, active=False), dict(fallen, is_party_member=False, alive=True)]
        game.area_objects = Mock(return_value={"creatures": actors})
        game.save = Mock()
        with self.assertRaisesRegex(kit.PlaythroughError, "defeated party"):
            game.checkpoint("Ambush")
        game.save.assert_not_called()
        self.assertFalse((self.root / "checkpoints.json").exists())

    def test_new_slots_and_log_cursor(self):
        game = self.game
        game.wait_settle = Mock(return_value={"mode": "explore", "area": "town"})
        def save(**params):
            self.assertEqual(params["format"], "original")
            self.assertNotIn("slot", params)
            slot = f"Slot_{game.save.call_count}"
            path = self.root / f"{slot}.das"
            path.write_bytes(b"GFF ")
            Path(str(path) + ".met").touch()
            return dict(bytes=4, slot=slot, path=str(path), character="AgyWarden", load="AgyWarden/" + slot,
                        unwritten=0, duplicateIds=[])
        game.save = Mock(side_effect=save)
        game.screenshot = lambda path: Path(path).write_bytes(b"\x89PNG\r\n\x1a\n\0\0\0\0IEND\xaeB`\x82")
        game.rpc = Mock(side_effect=lambda method: {"source": method})
        game.watchdog = Mock(return_value={"issues": []})
        first = {"time": "start", "level": "WARN"}
        game.log = Mock(side_effect=[{"lines": [first]}, {"lines": [first], "next": 40},
                                     {"lines": [first]}, {"lines": [], "next": 45}])
        game.checkpoint("Test")
        game.checkpoint("Test")
        entries = json.loads((self.root / "checkpoints.json").read_text())
        self.assertEqual([e["warnings"] for e in entries], [1, 0])
        self.assertEqual(game.log.call_args.kwargs["since"], 40)
        self.assertEqual([e["save"]["load"] for e in entries], ["AgyWarden/Slot_1", "AgyWarden/Slot_2"])
        for entry in entries:
            folder = self.root / entry["folder"]
            self.assertEqual(json.loads((folder / "save.json").read_text()), entry["save"])
            state = json.loads((folder / "state.json").read_text())
            self.assertEqual(state, {
                "status": {"source": "status"}, "snapshot": {"source": "snapshot"},
                "area_objects": {"source": "area_objects"}, "journal": {"source": "journal"},
                "watchdog": {"issues": []}, "perf": {"source": "perf"}, "party": {"source": "party"},
            })
            self.assertTrue((folder / "screen.png").exists())

    @patch.object(kit.time, "sleep")
    def test_dialogue_does_not_double_submit(self, _):
        game = self.game
        line = dict(speaker="Guard", line="Help?", replies=["Attack", "Let me help"])
        game.status = Mock(side_effect=[{"conversation": v} for v in (True, True, False)])
        game.dialogue = Mock(return_value=line)
        game.choose = Mock()
        self.assertEqual(game.run_dialogue()[0]["reply"], 2)
        game.choose.assert_called_once_with(reply=2)

    @patch.object(kit.time, "sleep")
    def test_walk_stall(self, _):
        game = self.game
        game.rpc = Mock(return_value={})
        game.status = Mock(return_value={"paused": False})
        game.party = Mock(return_value={"controlled": 1})
        game.area_objects = Mock(return_value={"hero": {"position": [1, 2, 3], "id": 1}, "area": "town"})
        with patch.object(kit.time, "monotonic", side_effect=range(50)):
            with self.assertRaisesRegex(kit.PlaythroughError, "walk stalled"):
                game.walk_to(20, 30)
        self.assertEqual(game.rpc.call_args_list[0], call("command", tag="#1", kind="move", to=[20, 30],
                                                        player=True, clear=True))

    @patch.object(kit.time, "sleep")
    def test_walk_around_forest_detour(self, _):
        game = self.game
        game.status = Mock(return_value={"paused": False})
        game.party = Mock(return_value={"controlled": 3})
        game.command = Mock()
        route = [(130, 83), (140, 87), (150, 90), (160, 93), (164, 99), (124, 117)]
        game.area_objects = Mock(side_effect=[
            dict(area="forest", hero=dict(id=3, position=pos)) for pos in route
        ])
        with patch.object(kit.time, "monotonic", side_effect=range(0, 50, 2)):
            self.assertEqual(game.walk_to(124, 117)["position"], route[-1])
        game.command.assert_called_once()

    @patch.object(kit.time, "sleep")
    def test_walk_through_follower_autosave(self, _):
        game = self.game
        ready = dict(paused=False, loading=False, mode="explore", conversation=False)
        game.status = Mock(side_effect=[ready, dict(ready, paused=True, mode="loading")])
        game.wait_settle = Mock(return_value=ready)
        game.party = Mock(return_value={"controlled": 3})
        game.command = Mock()
        game.tutorials = Mock()
        game.area_objects = Mock(side_effect=[
            dict(area="forest", hero=dict(id=3, position=pos)) for pos in ([122, 76], [130, 83])
        ])
        self.assertEqual(game.walk_to(130, 83)["position"], [130, 83])
        game.wait_settle.assert_called_once_with()
        game.tutorials.assert_not_called()
        game.command.assert_called_once()

    @patch.object(kit.time, "sleep")
    def test_playback_progress_before_skip_and_load_failure(self, _):
        game = self.game
        ready = dict(loading=False, conversation=False, mode="explore")
        game.status = Mock(return_value=ready)
        game.movie = Mock(side_effect=[{"name": "intro", "seconds": 0}, {"name": "intro", "seconds": 1},
                                       {}, {}, {}])
        with patch.object(kit.time, "monotonic", side_effect=range(50)):
            self.assertEqual(game.wait_settle(skip=True), ready)
        self.assertEqual(game.movie.call_args_list, [call(), call(), call(skip=True), call(), call()])
        game.status.return_value = dict(ready, load={"status": "failed"})
        with self.assertRaisesRegex(kit.PlaythroughError, "failed"):
            game.wait_settle()

    def test_automated_play_consumes_only_tutorial_pauses(self):
        game = self.game
        game.tutorials = Mock(side_effect=[dict(paused=True, trainingMode=0, entries=[]),
                                           dict(worldPaused=False), dict(paused=False)])
        game._check_pause({"paused": True})
        with self.assertRaisesRegex(kit.PlaythroughError, "game paused"):
            game._check_pause({"paused": True})
        self.assertEqual(game.tutorials.call_args_list, [call(), call(consume="all"), call()])

    @patch.object(kit.time, "sleep")
    def test_first_walk_completes_camera_and_move_training(self, _):
        game = self.game
        game.input = Mock()
        game.party = Mock()
        game.tutorials = Mock(side_effect=[dict(trainingMode=n, worldPaused=bool(n)) for n in (1, 2, 2, 0)])
        self.assertTrue(game._check_pause({"paused": True, "mode": "explore"}, destination=[1, 2]))
        self.assertEqual(game.input.call_args_list, [call(wheel=8), call(key="Space")])
        game.party.assert_called_once_with(order=[1, 2])

    def test_retry_restores_flags(self):
        game = self.game
        game.rpc = Mock(return_value={})
        game.wait_settle = Mock()
        game._fight = Mock(side_effect=[False, True])
        game._loot = Mock(return_value=[])
        game.save = Mock(return_value={"load": "own:AgyWarden/Slot_1"})
        game.load = Mock(return_value={"requestId": 7})
        game.immortal = Mock()
        actor = dict(id=1, active=True, is_party_member=True, immortal=False, hostile_to_hero=False)
        enemy = dict(id=2, active=True, is_party_member=False, alive=True, hostile_to_hero=True, position=[0, 1, 0])
        protected = dict(actor, id=3, immortal=True)
        game.area_objects = Mock(return_value=dict(hero=dict(position=[0, 0, 0]), creatures=[actor, protected, enemy]))
        self.assertTrue(game.fight_nearby()["retried"])
        game.load.assert_called_once_with(save="own:AgyWarden/Slot_1")
        game.wait_settle.assert_called_once_with(request_id=7)
        self.assertEqual(game.immortal.call_args_list, [call(tag="#1", value=True), call(tag="#1", value=False)])

    @patch.object(kit.time, "sleep")
    def test_cutscene_skip_stops_before_reply(self, _):
        game = self.game
        cut = dict(name="intro", seconds=1, line=True, holdingReplies=True)
        held = dict(loading=False, conversation=True, mode="dialog", cutscene=cut)
        ready = dict(held, cutscene=dict(cut, holdingReplies=False))
        game.status = Mock(side_effect=[held, held, ready])
        game.movie = Mock(return_value={})
        game.dialogue = Mock(return_value=None)
        game.cutscene = Mock()
        self.assertEqual(game.wait_settle(skip=True), ready)
        game.cutscene.assert_called_once_with(skip=True)

    @patch.object(kit.time, "sleep")
    def test_dialogue_loop(self, _):
        game = self.game
        game.status = Mock(return_value={"conversation": True})
        game.dialogue = Mock(side_effect=[dict(speaker="Guard", line=line, replies=["Go"])
                                          for line in ("A", "B") * 4])
        game.choose = Mock()
        with self.assertRaisesRegex(kit.PlaythroughError, "dialogue loop"):
            game.run_dialogue()
        self.assertEqual(game.choose.call_count, 6)

    def test_chargen_options_accepts_each_step_and_independent_gender(self):
        game = self.game
        game.rpc = Mock()
        step = {}
        for field, value in self.identity.items():
            game.chargen_options(**step)
            wire = {"class" if k == "class_" else k: v.value for k, v in step.items()}
            game.rpc.assert_called_with("chargen_options", **wire)
            step[field] = value
        game.chargen_options(gender=kit.Gender.MALE)
        game.rpc.assert_called_with("chargen_options", gender="MALE")
        game.chargen_options(race=kit.Race.HUMAN, gender=kit.Gender.MALE)
        game.rpc.assert_called_with("chargen_options", race="HUMAN", gender="MALE")
        with self.assertRaises(ValueError):
            game.chargen_options(class_=kit.Class.MAGE)

    @patch.object(kit.bridge, "rpc")
    def test_chargen_requeries_modded_backgrounds_and_accepts_dalish_mage(self, rpc):
        rpc.side_effect = [{"next": "background", "choices": ["CIRCLE"]},
                           {"next": "background", "choices": ["CIRCLE", "DALISH"]}, {"id": 7}]
        mage = dict(race=kit.Race.ELF, class_=kit.Class.MAGE)
        self.assertEqual(self.game.chargen_options(**mage)["choices"], ["CIRCLE"])
        self.assertIn("DALISH", self.game.chargen_options(**mage)["choices"])
        result = self.game.chargen(**mage, gender=kit.Gender.FEMALE, background=kit.Background.DALISH)
        self.assertEqual(result, {"id": 7})
        hero = {"race": "ELF", "class": "MAGE", "gender": "FEMALE", "background": "DALISH"}
        self.assertEqual(rpc.call_args, call("paragon/chargen_create", hero, timeout=30, port=17842))

    def test_chargen_requires_a_closed_identity_before_rpc(self):
        self.game.rpc = Mock()
        for params in [{}, dict(self.identity, gender=1), dict(self.identity, class_="UNKNOWN"),
                       dict(self.identity, race="elf"), dict(self.identity, result=1)]:
            with self.subTest(params=params), self.assertRaises((TypeError, ValueError)):
                self.game.chargen(**params)
        self.game.rpc.assert_not_called()

    def test_chargen_cli_accepts_wire_class_and_preserves_explicit_options(self):
        choices = {"race": "HUMAN", "class": "WARRIOR", "background": "NOBLE", "gender": "MALE",
                   "preset": 0, "name": "AgyNoble", "soundSet": "voice", "attributes": [[1, 3]], "abilities": [123]}
        with patch("sys.argv", ["kit", "chargen", "--params", json.dumps(choices)]), patch("builtins.print"):
            with patch.object(kit.bridge, "rpc", return_value={}) as rpc:
                kit.main()
                self.assertEqual(rpc.call_args.args, ("paragon/chargen_create", choices))

    @patch.object(kit.time, "sleep")
    def test_chargen_waits_for_the_creation_movie_then_refuses_other_errors(self, _):
        game = self.game
        early = kit.PlaythroughError("chargen failed (the creation movie has not begun creation yet)")
        game.rpc = Mock(side_effect=[early, early, {"id": 1, "messages": []}])
        self.assertEqual(game.chargen(**self.identity), {"id": 1, "messages": []})
        request = call("chargen_create", **{"race": "ELF", "class": "ROGUE", "background": "CITY", "gender": "FEMALE"})
        self.assertEqual(game.rpc.call_args_list, [request] * 3)
        game.rpc = Mock(side_effect=kit.PlaythroughError("chargen failed (character creation is not open)"))
        with self.assertRaisesRegex(kit.PlaythroughError, "not open"):
            game.chargen(**self.identity)
        self.assertEqual(game.rpc.call_args_list, [request])

    def test_first_levelup_opens_training_screen_before_spending(self):
        game = self.game
        game.journal = Mock(return_value={"party": [{"id": 3, "class": 2, "can_level_up": True}]})
        game.tutorials = Mock(side_effect=[{"trainingMode": 4}, {"trainingMode": 0}])
        game.status = Mock(return_value={"mode": "explore"})
        game.wait_settle = Mock(side_effect=[{"mode": "chargen"}, {"mode": "explore"}])
        game.object = Mock(return_value={"abilities": []})
        points = dict(attribute=0, skill=0, talent=1, specialization=0)
        spent = dict(points, talent=0)
        game.rpc = Mock(side_effect=[
            {}, {}, dict(points=points, abilities=[dict(id=10204, kind=1, prereq=0, depth=0)]),
            dict(before=points, after=spent), dict(points=spent, abilities=[]),
        ])
        game.level_up_party()
        self.assertEqual(game.rpc.call_args_list, [
            call("gui", action="send", text="GoToLevelUp 3 0"), call("input", key="Escape"),
            call("levelup", tag="#3", options=True), call("levelup", tag="#3", abilities=[10204]),
            call("levelup", tag="#3", options=True),
        ])

    def test_levelup_training_cannot_spend_if_screen_did_not_open(self):
        game = self.game
        game.journal = Mock(return_value={"party": [{"id": 3, "class": 2, "can_level_up": True}]})
        game.tutorials = Mock(return_value={"trainingMode": 4})
        game.status = game.wait_settle = Mock(return_value={"mode": "explore"})
        game.gui = Mock()
        game.input = Mock()
        game.levelup = Mock()
        with self.assertRaisesRegex(kit.PlaythroughError, "did not complete training"):
            game.level_up_party()
        game.input.assert_not_called()
        game.levelup.assert_not_called()

    def test_levelup_refreshes_options_and_spends_each_pool(self):
        game = self.game
        game.tutorials = Mock(return_value={"trainingMode": 0})
        game.journal = Mock(return_value={"party": [{"id": 1, "class": 2, "can_level_up": True},
                                                   {"id": 2, "can_level_up": False}]})
        game.object = Mock(return_value={"abilities": [19], "totals": {str(i): [12] for i in range(1, 7)}})
        points = dict(attribute=1, skill=1, talent=1, specialization=1)

        def levelup(tag, **params):
            self.assertEqual(tag, "#1")
            if params.get("options"):
                return dict(points=points.copy(), specializations=[10],
                            abilities=[dict(id=20, kind=1, prereq=19, depth=2),
                                       dict(id=30, kind=3, prereq=0, depth=0)])
            before = points.copy()
            pool = "attribute" if "attributes" in params else "specialization" if "specializations" in params else (
                "skill" if params["abilities"] == [30] else "talent")
            points[pool] -= 1
            return dict(before=before, after=points.copy())

        game.levelup = levelup
        result, = game.level_up_party()
        self.assertEqual(result["spent"], [{"attributes": [[4, 1]]}, {"specializations": [10]},
                                           {"abilities": [20]}, {"abilities": [30]}])
        self.assertFalse(any(result["left"].values()))

    def test_gear_and_tactics_preserve_fixed_items_and_edits(self):
        game = self.game
        game.journal = Mock(return_value={"party": [{"id": 1}]})
        game.tactics = Mock(return_value=dict(dirty=True, presets=[3, 4]))
        game.setup_party_tactics()
        game.tactics.assert_called_with(id=1, enabled=True)
        game.tactics.return_value["dirty"] = False
        game.setup_party_tactics()
        game.tactics.assert_called_with(id=1, enabled=True, preset=3)
        old = dict(id=1, value=5, base=7, slots=8, damaged=False, fixed=False)
        better = dict(old, id=2, value=8)
        game.object = Mock(return_value=dict(equipped={"3": old}, inventory=[
            dict(old, id=3, value=90, fixed=True), better, dict(old, id=4, value=12, base=8)]))
        game.equip = Mock(return_value={"equipped": True})
        game.equip_best_gear()
        game.equip.assert_called_once_with(tag="#1", item=2, slot=3)

    @patch.object(kit.time, "sleep")
    def test_fight_orders_and_single_take_per_bag(self, _):
        game = self.game
        game.setup_party_tactics = Mock()
        game.status = Mock(return_value=dict(mode="combat", loading=False, conversation=False))
        game.watchdog = Mock(return_value={"issues": [dict(kind="idle_in_combat", id=2)]})
        game.command = Mock()
        game.quickbar = Mock(return_value={"slots": [dict(usable=True, hostile=True, item_tag=None, ability=9)]})
        game.loot = Mock(return_value={"failed": False})
        hero = dict(id=1, active=True, position=[0, 0, 0], is_party_member=True, is_controlled=True, dead=False,
                    hostile_to_hero=False, alive=True, current_command=None, queued_commands=0)
        enemy = dict(hero, id=3, position=[1, 0, 0], is_party_member=False, hostile_to_hero=True, is_controlled=False)
        party = [hero, dict(hero, id=2, is_controlled=False)]
        fight = dict(hero=hero, creatures=party + [enemy])
        won = dict(hero=hero, creatures=party + [dict(enemy, dead=True, alive=False, lootable=True, body_bag=4)],
                   placeables=[dict(id=4, body_bag=True, has_items=1)])
        game.area_objects = Mock(side_effect=[fight, fight, won, won])
        game.fight_nearby(allow_immortal_fallback=False)
        self.assertEqual(game.command.call_args_list, [
            call(kind="ability", tag="#1", targetId=3, ability=9), call(kind="attack", tag="#2", targetId=3)])
        game.loot.assert_called_once_with(container=3)

    @patch.object(kit.time, "sleep")
    def test_fight_orders_members_waiting_for_want_of_a_target(self, _):
        game = self.game
        game.setup_party_tactics = Mock()
        game.status = Mock(return_value=dict(mode="combat", loading=False, conversation=False))
        game.watchdog = Mock(return_value={"issues": []})
        game.command = Mock()
        game.quickbar = Mock(return_value={"slots": []})
        game.loot = Mock(return_value={"failed": False})
        # script.ldf COMMAND_TYPE_WAIT is 13 in the current_command reply.
        hero = dict(id=1, active=True, position=[0, 0, 0], is_party_member=True, is_controlled=True, dead=False,
                    hostile_to_hero=False, alive=True, current_command=13, queued_commands=0)
        enemy = dict(hero, id=3, position=[20, 0, 0], is_party_member=False, hostile_to_hero=True,
                     is_controlled=False, current_command=13)
        queued = dict(hero, id=2, queued_commands=1)
        fight = dict(hero=hero, creatures=[hero, queued, enemy])
        won = dict(hero=hero, creatures=[hero, queued, dict(enemy, dead=True, alive=False, lootable=False)], placeables=[])
        game.area_objects = Mock(side_effect=[fight, fight, won, won])
        game.fight_nearby(allow_immortal_fallback=False)
        game.command.assert_called_once_with(kind="attack", tag="#1", targetId=3)

    def test_loot_takes_only_accessible_drops_after_corpse_decay(self):
        actor = dict(id=2, active=False, dead=True, lootable=True, is_party_member=False, body_bag=4)
        exposed = dict(id=4, template="gen_ip_bodybag", body_bag=False, active=True, usable=True, has_items=2)
        for creatures, drops, expected in [
            ([actor], [dict(exposed, body_bag=True, has_items=1)], []),
            ([], [exposed, dict(exposed, id=5, template="gen_ip_chest"), dict(exposed, id=6, active=False),
                  dict(exposed, id=7, usable=False), dict(exposed, id=8, has_items=0)], [call(container=4)]),
        ]:
            with self.subTest(creatures=creatures):
                self.game.loot = Mock(return_value={"failed": False})
                self.game.area_objects = Mock(return_value=dict(creatures=creatures, placeables=drops))
                self.game._loot()
                self.assertEqual(self.game.loot.call_args_list, expected)

    def test_nearby_fight_leaves_distant_quest_corpses_and_bags(self):
        game = self.game
        game.loot = Mock(return_value={"failed": False})

        def objects(kind="all", radius=float("inf")):
            bodies = [dict(id=i, active=True, dead=True, lootable=True, is_party_member=False, body_bag=i + 1)
                      for i, distance in [(3, 4), (5, 160)] if distance <= radius]
            bags = [dict(id=i, body_bag=True, has_items=1)
                    for i, distance in [(4, 4), (6, 160), (7, 200)] if distance <= radius]
            return dict(hero={"position": [0, 0, 0]}, creatures=[] if kind == "creatures" else bodies,
                        placeables=bags)

        game.area_objects = objects
        game.fight_nearby(allow_immortal_fallback=False)
        game.loot.assert_called_once_with(container=3)

    def test_unresponsive_engine_records_failing_method(self):
        with patch.object(kit.bridge, "rpc", side_effect=TimeoutError):
            with self.assertRaisesRegex(kit.PlaythroughError, "dialogue failed"):
                self.game.dialogue()
        record = json.loads((self.root / "events.jsonl").read_text())
        self.assertEqual((record["method"], record["error"]), ("dialogue", "TimeoutError"))


if __name__ == "__main__":
    unittest.main()
