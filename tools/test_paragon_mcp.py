"""paragon_compare (#84): python -m unittest tools/test_paragon_mcp.py (needs Pillow, as the tool does)."""

import json
import os
import sys
import tempfile
import unittest
from unittest.mock import DEFAULT, call, patch
from urllib.error import URLError

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import paragon_mcp  # noqa: E402

try:
    from PIL import Image
except ImportError:  # the tool itself refuses without it
    Image = None


@unittest.skipIf(Image is None, "Pillow is not installed")
class Compare(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        picture = os.path.join(folder.name, "frame.png")
        Image.new("RGB", (64, 40)).save(picture)

        patcher = patch.multiple(
            paragon_mcp, game=DEFAULT, eluvian=DEFAULT, rpc=DEFAULT, paragon_interface_hidden=DEFAULT,
            screenshot=DEFAULT,
        )
        self.endpoints = patcher.start()
        self.addCleanup(patcher.stop)
        self.endpoints["game"].return_value = {"root": folder.name, "port": 15702}
        self.endpoints["paragon_interface_hidden"].return_value = False
        self.endpoints["screenshot"].return_value = {"path": picture}
        self.game_replies = {
            "photocam_state": {"on": False},
            "photocam_toggle": {},
            "photocam_pose": {"fovDegrees": 42.5},
            "screenshot": {"file": picture},
        }
        self.paragon_replies = {
            "paragon/status": {"paused": False},
            "paragon/pause": {},
            "paragon/camera": {"fov": 42.500004},
        }
        self.endpoints["eluvian"].side_effect = lambda name, *args, **kwargs: self.game_replies[name]
        self.endpoints["rpc"].side_effect = lambda name, *args, **kwargs: self.paragon_replies[name]
        self.view = {"eye": [1, 2, 3], "target": [4, 5, 6], "eluvianPort": 8930}

    def test_camera_uses_the_reported_fov_for_omitted_and_clamped_requests(self):
        for request, pose, reported, camera in [
            ({}, {}, 42.5, 42.500004),
            ({"fov": 150}, {"fovDegrees": 150}, 120, 120),
        ]:
            with self.subTest(request=request):
                self.game_replies["photocam_pose"] = {"fovDegrees": reported}
                self.paragon_replies["paragon/camera"] = {"fov": camera}
                result = paragon_mcp.compare({**self.view, **request})
                self.endpoints["eluvian"].assert_any_call(
                    "photocam_pose", {"eye": self.view["eye"], "lookAt": self.view["target"], **pose}, port=8930,
                )
                self.endpoints["rpc"].assert_any_call(
                    "paragon/camera", {"position": self.view["eye"], "target": self.view["target"], "fov": reported},
                    port=15702,
                )
                self.assertEqual(result["meanDifference"], [0.0, 0.0, 0.0])

    def test_invalid_photocam_fov_stops_before_capture(self):
        eluvian = self.endpoints["eluvian"]
        for reply in ({}, {"fovDegrees": float("nan")}, {"fovDegrees": True}):
            with self.subTest(reply=reply):
                eluvian.reset_mock()
                self.game_replies["photocam_pose"] = reply
                with self.assertRaisesRegex(RuntimeError, "photocam_pose.*vertical FOV"):
                    paragon_mcp.compare(self.view)
                self.assertNotIn("screenshot", [record.args[0] for record in eluvian.call_args_list])
                self.assertEqual(eluvian.call_args, call("photocam_toggle", {"on": False}, port=8930))
                self.endpoints["rpc"].assert_not_called()

    def test_paragon_fov_must_match_before_capture(self):
        for reply in ({"fov": 60}, {"fov": None}):
            with self.subTest(reply=reply):
                self.endpoints["rpc"].reset_mock()
                self.endpoints["paragon_interface_hidden"].reset_mock()
                self.paragon_replies["paragon/camera"] = reply
                with self.assertRaisesRegex(RuntimeError, "paragon/camera.*vertical FOV"):
                    paragon_mcp.compare(self.view)
                self.endpoints["screenshot"].assert_not_called()
                self.assertEqual(self.endpoints["rpc"].call_args, call("paragon/pause", {"paused": False}, port=15702))
                self.assertEqual(
                    self.endpoints["paragon_interface_hidden"].call_args,
                    call(self.endpoints["game"].return_value, False),
                )


@unittest.skipIf(Image is None, "Pillow is not installed")
class Compose(unittest.TestCase):
    def test_pair_places_game_on_left_at_default_or_requested_size(self):
        vanilla = Image.new("RGB", (160, 100), (200, 10, 10))
        paragon = Image.new("RGB", (320, 200), (10, 10, 200))
        for size, width, height in [(None, 160, 100), ((80, 50), 80, 50)]:
            with self.subTest(size=size):
                pair, difference, mean = paragon_mcp.compose(vanilla, paragon, size)
                self.assertEqual(pair.size, (2 * width, height))
                self.assertEqual(difference.size, (width, height))
                self.assertEqual(pair.getpixel((10, height // 2)), (200, 10, 10))
                self.assertEqual(pair.getpixel((width + 10, height // 2)), (10, 10, 200))
                self.assertEqual([round(m) for m in mean], [190, 0, 190])

    def test_difference_is_local_to_changed_pixels(self):
        vanilla = Image.new("RGB", (64, 40))
        vanilla.putpixel((5, 5), (255, 255, 255))
        for red, size, bounds in [(0, (64, 40), None), (40, None, (30, 20, 31, 21))]:
            with self.subTest(red=red):
                paragon = vanilla.copy()
                paragon.putpixel((30, 20), (red, 0, 0))
                _, difference, mean = paragon_mcp.compose(vanilla, paragon, size)
                self.assertEqual(difference.getbbox(), bounds)
                self.assertEqual(difference.getpixel((30, 20)), (red, 0, 0))
                self.assertEqual(mean, [red / (64 * 40), 0.0, 0.0])

    def test_another_aspect_is_refused(self):
        # The same vertical field of view shows a wider view in the wider window: the two cannot be differenced.
        with self.assertRaises(RuntimeError):
            paragon_mcp.compose(Image.new("RGB", (160, 100)), Image.new("RGB", (160, 90)))


class CommandTarget(unittest.TestCase):
    def test_target_id_is_an_unsigned_object_id(self):
        tools = paragon_mcp.handle({"id": 1, "method": "tools/list"})["result"]["tools"]
        command = next(tool for tool in tools if tool["name"] == "paragon_command")
        fields = command["inputSchema"]["properties"]
        self.assertEqual(fields["target"], {"type": "string", "minLength": 1})
        self.assertEqual(fields["targetId"], {"type": "integer", "minimum": 0, "maximum": 2**32 - 1})

    @patch.object(paragon_mcp, "game", return_value={"port": 15702})
    @patch.object(paragon_mcp, "rpc")
    def test_malformed_target_id_cannot_fall_back_to_a_tag(self, rpc, game):
        command = paragon_mcp.TOOLS["paragon_command"][0]
        args = {"tag": "player", "kind": "talk", "target": "father"}
        for value in (None, True, "7", 1.5, -1, 2**32):
            with self.subTest(value=value), self.assertRaises(ValueError):
                command(dict(args, targetId=value))
        rpc.assert_not_called()
        command(args)
        command(dict(args, targetId=527))
        self.assertEqual(rpc.call_args_list, [
            call("paragon/command", args, port=15702),
            call("paragon/command", dict(args, targetId=527), port=15702),
        ])


class CharacterTool(unittest.TestCase):
    def test_list_requires_four_independent_choices(self):
        tools = paragon_mcp.handle({"id": 1, "method": "tools/list"})["result"]["tools"]
        schema = next(tool["inputSchema"] for tool in tools if tool["name"] == "paragon_chargen")
        identity = {
            "race": ["DWARF", "ELF", "HUMAN"], "class": ["WARRIOR", "MAGE", "ROGUE"],
            "background": ["DALISH", "COMMONER", "CITY", "CIRCLE", "NOBLE"], "gender": ["MALE", "FEMALE"],
        }
        self.assertEqual(set(schema["required"]), set(identity))
        self.assertFalse(schema["additionalProperties"])
        fields = schema["properties"]
        self.assertEqual(set(fields), {*identity, "instance", "preset", "name", "soundSet", "attributes", "abilities"})
        for key, values in identity.items():
            self.assertEqual(fields[key], {"type": "string", "enum": values})

        self.assertNotIn("oneOf", schema)
        self.assertNotIn("anyOf", schema)
        self.assertEqual(fields["preset"], {"type": "integer", "minimum": 0, "maximum": 2**32 - 1})
        self.assertEqual(fields["attributes"]["items"], {
            "type": "array", "minItems": 2, "maxItems": 2, "items": {"type": "integer"},
        })
        self.assertEqual(fields["abilities"]["items"], {"type": "integer"})

    @patch.object(paragon_mcp, "rpc")
    def test_modded_backgrounds_follow_the_selected_instance(self, rpc):
        def invoke(tool, instance, args):
            params = {"name": tool, "arguments": dict(args, instance=instance)}
            result = paragon_mcp.handle({"id": 2, "method": "tools/call", "params": params})["result"]
            self.assertNotIn("isError", result)
            return json.loads(result["content"][0]["text"])

        games = {"base": {"process": FakeProcess(1), "port": 16004},
                 "mod": {"process": FakeProcess(2), "port": 16005}}
        rpc.side_effect = [{"next": "background", "choices": ["CIRCLE"]},
                           {"next": "background", "choices": ["CIRCLE", "DALISH"]}, {"id": 7}]
        mage = {"race": "ELF", "class": "MAGE"}
        hero = dict(mage, gender="FEMALE", background="DALISH")
        with patch.dict(paragon_mcp.state, games=games):
            self.assertEqual(invoke("paragon_chargen_options", "base", mage)["choices"], ["CIRCLE"])
            self.assertIn("DALISH", invoke("paragon_chargen_options", "mod", mage)["choices"])
            self.assertEqual(invoke("paragon_chargen", "mod", hero), {"id": 7})
        self.assertEqual(rpc.call_args_list, [
            call("paragon/chargen_options", mage, port=16004),
            call("paragon/chargen_options", mage, port=16005),
            call("paragon/chargen_create", hero, port=16005),
        ])

    @patch.object(paragon_mcp, "game", return_value={"port": 16004})
    @patch.object(paragon_mcp, "rpc", return_value={"next": "class", "choices": ["WARRIOR", "ROGUE"]})
    def test_options_accept_only_valid_steps_and_route_to_the_read_method(self, rpc, game):
        tools = paragon_mcp.handle({"id": 1, "method": "tools/list"})["result"]["tools"]
        schema = next(tool["inputSchema"] for tool in tools if tool["name"] == "paragon_chargen_options")
        self.assertEqual(set(schema["properties"]), {"race", "class", "background", "gender", "instance"})
        self.assertFalse(schema.get("required"))
        self.assertFalse(schema["additionalProperties"])
        self.assertEqual(schema["dependentRequired"], {"class": ["race"], "background": ["class"]})
        query = paragon_mcp.TOOLS["paragon_chargen_options"][0]
        self.assertNotIn("anyOf", schema)
        for args in [{"class": "MAGE"}, {"race": "ELF", "background": "CITY"}, {"race": "UNKNOWN"},
                     {"gender": 2}, {"preset": 0}]:
            with self.subTest(args=args), self.assertRaises(ValueError):
                query(args)
        rpc.assert_not_called()
        self.assertEqual(query({"race": "DWARF"}), rpc.return_value)
        rpc.assert_called_once_with("paragon/chargen_options", {"race": "DWARF"}, port=16004)

    @patch.object(paragon_mcp, "game", return_value={"port": 16004})
    @patch.object(paragon_mcp, "rpc", return_value={"id": 3})
    def test_tool_rejects_invalid_choices_and_private_polls_before_rpc(self, rpc, game):
        def create(args):
            params = {"name": "paragon_chargen", "arguments": args}
            return paragon_mcp.handle({"id": 2, "method": "tools/call", "params": params})["result"]

        choices = {"race": "ELF", "class": "MAGE", "background": "CIRCLE", "gender": "FEMALE"}
        for args in [{}, {"result": 7}, dict(choices, result=7), dict(choices, unknown="value"),
                     dict(choices, race="UNKNOWN"), dict(choices, gender="male"),
                     *({k: v for k, v in choices.items() if k != key} for key in choices),
                     *({**choices, key: 1} for key in choices),
                     *(dict(choices, preset=p) for p in (True, -1, 0.5, 2**32))]:
            with self.subTest(args=args):
                self.assertTrue(create(args)["isError"])
        rpc.assert_not_called()
        self.assertNotIn("isError", create(dict(choices, instance="test", preset=0)))
        rpc.assert_called_once_with("paragon/chargen_create", dict(choices, preset=0), port=16004)


@patch.object(paragon_mcp.time, "sleep")
@patch.object(paragon_mcp, "_rpc_once")
class CharacterCreation(unittest.TestCase):
    choices = {"race": "ELF", "class": "MAGE", "background": "CIRCLE", "gender": "FEMALE", "preset": 1}

    def test_an_older_game_never_receives_a_legacy_creation_request(self, rpc, sleep):
        with self.assertRaises(ValueError):
            paragon_mcp.rpc("paragon/chargen", self.choices)
        rpc.side_effect = RuntimeError("Method not found")
        with self.assertRaisesRegex(RuntimeError, "Method not found"):
            paragon_mcp.rpc("paragon/chargen_create", self.choices)
        rpc.assert_called_once_with("paragon/chargen_create", self.choices, 10.0, paragon_mcp.PORT)
        sleep.assert_not_called()

    def test_only_the_creation_id_is_polled_on_the_original_port(self, rpc, sleep):
        ticket = 2**64 - 1
        hero = {"id": 3, "messages": ["made"]}
        rpc.side_effect = [{"creating": ticket}, {"creating": ticket}, hero]
        self.assertEqual(paragon_mcp.rpc("paragon/chargen_create", self.choices, timeout=3, port=16004), hero)
        self.assertEqual(rpc.call_args_list, [
            call("paragon/chargen_create", self.choices, 3, 16004),
            call("paragon/chargen_create", {"result": ticket}, 3, 16004),
            call("paragon/chargen_create", {"result": ticket}, 3, 16004),
        ])
        self.assertEqual(sleep.call_count, 2)

    def test_loading_the_origin_can_time_out_result_reads_before_success(self, rpc, sleep):
        hero = {"id": 3, "messages": ["made"]}
        rpc.side_effect = [{"creating": 7}, TimeoutError(), URLError(TimeoutError()), hero]
        self.assertEqual(paragon_mcp.rpc("paragon/chargen_create", self.choices), hero)
        self.assertEqual([c.args[1] for c in rpc.call_args_list], [self.choices] + [{"result": 7}] * 3)

    def test_initial_timeout_and_non_timeout_network_errors_are_not_retried(self, rpc, sleep):
        rpc.side_effect = [TimeoutError(), {"creating": 7}, URLError(ConnectionRefusedError())]
        with self.assertRaises(TimeoutError):
            paragon_mcp.rpc("paragon/chargen_create", self.choices)
        with self.assertRaises(URLError):
            paragon_mcp.rpc("paragon/chargen_create", self.choices)
        self.assertEqual(rpc.call_count, 3)

    def test_no_poll_for_immediate_results_or_other_methods(self, rpc, sleep):
        for method, params, reply in [("paragon/chargen_create", self.choices, {"id": 3}),
                                      ("paragon/status", None, {"creating": 3})]:
            rpc.return_value = reply
            self.assertEqual(paragon_mcp.rpc(method, params), reply)
        self.assertEqual(rpc.call_count, 2)
        sleep.assert_not_called()

    def test_creation_failure_stops_polling(self, rpc, sleep):
        rpc.side_effect = [{"creating": 0}, RuntimeError("portrait failed")]
        with self.assertRaisesRegex(RuntimeError, "portrait failed"):
            paragon_mcp.rpc("paragon/chargen_create", self.choices)
        self.assertEqual(rpc.call_count, 2)
        self.assertEqual(rpc.call_args.args[1], {"result": 0})

    def test_invalid_or_changed_creation_id_cannot_select_another_hero(self, rpc, sleep):
        for pending in [True, "1", -1, 2**64, 2]:
            with self.subTest(pending=pending):
                rpc.return_value = {"creating": pending}
                with self.assertRaisesRegex(RuntimeError, "creation ID"):
                    paragon_mcp.rpc("paragon/chargen_create", {"result": 1})
        sleep.assert_not_called()

    @patch.object(paragon_mcp.time, "monotonic", side_effect=[0.0, 59.5, 60.1])
    def test_poll_deadline_also_caps_the_http_timeout(self, clock, rpc, sleep):
        rpc.side_effect = [{"creating": 7}, TimeoutError()]
        with self.assertRaisesRegex(RuntimeError, "timed out.*7"):
            paragon_mcp.rpc("paragon/chargen_create", self.choices)
        self.assertEqual(rpc.call_count, 2)
        self.assertEqual(rpc.call_args, call("paragon/chargen_create", {"result": 7}, 0.5, paragon_mcp.PORT))


class Equip(unittest.TestCase):
    def test_equip_uses_the_inventory_object_id(self):
        tools = paragon_mcp.handle({"id": 1, "method": "tools/list"})["result"]["tools"]
        schema = next(t["inputSchema"] for t in tools if t["name"] == "paragon_equip")
        fields = schema["properties"]
        self.assertEqual(fields["item"], {"type": "integer", "minimum": 0, "maximum": 2**32 - 1})
        self.assertEqual(fields["slot"], {"type": "integer", "enum": [*range(32), 255]})
        self.assertEqual(set(schema["required"]), {"tag", "item"})
        args = {"tag": "player", "item": 40017, "slot": 4}
        with patch.object(paragon_mcp, "game", return_value={"port": 15702}), \
                patch.object(paragon_mcp, "rpc", return_value={"equipped": True}) as rpc:
            paragon_mcp.call("paragon_equip", args)
            rpc.assert_called_once_with("paragon/equip", args, port=15702)


class FakeProcess:
    def __init__(self, pid, returncode=None):
        self.pid = pid
        self.returncode = returncode

    def poll(self):
        return self.returncode


class LaunchAndInstances(unittest.TestCase):
    def setUp(self):
        self.saved_state = (dict(paragon_mcp.state["games"]), paragon_mcp.state["last"], paragon_mcp.state["id"])
        paragon_mcp.state["games"] = {}
        paragon_mcp.state["last"] = None
        self.addCleanup(self._restore_state)

    def _restore_state(self):
        paragon_mcp.state["games"], paragon_mcp.state["last"], paragon_mcp.state["id"] = self.saved_state

    def _make_fake_exe(self, root, with_remote=True):
        exe = paragon_mcp.default_exe(root)
        os.makedirs(os.path.dirname(exe), exist_ok=True)
        with open(exe, "wb") as f:
            f.write(b"paragon/status" if with_remote else b"plain binary")
        return exe

    def test_has_remote_accepts_lto_plugin_marker(self):
        with tempfile.TemporaryDirectory() as root:
            exe = paragon_mcp.default_exe(root)
            os.makedirs(os.path.dirname(exe), exist_ok=True)
            with open(exe, "wb") as f:
                f.write(b"paragon_engine::remote::ParagonRemotePlugin")
            self.assertTrue(paragon_mcp.has_remote(exe))
            with open(exe, "wb") as f:
                f.write(b"plain binary")
            self.assertFalse(paragon_mcp.has_remote(exe))

    # #29: stale exited instances must not forward commands or reuse port associations.
    def test_stale_instance_cannot_send_commands_to_replacement_on_same_port(self):
        with tempfile.TemporaryDirectory() as root:
            exe = self._make_fake_exe(root)
            old_proc = FakeProcess(pid=101, returncode=0)  # already exited
            new_proc = FakeProcess(pid=202, returncode=None)
            paragon_mcp.state["games"]["old"] = {"process": old_proc, "port": 15702, "exe": exe, "root": root}
            paragon_mcp.state["last"] = "old"

            # Even before a replacement launches, forwarding to an exited instance fails.
            with patch.object(paragon_mcp, "rpc") as rpc_mock:
                with self.assertRaisesRegex(RuntimeError, "not running"):
                    paragon_mcp.forward("paragon/pause")({"instance": "old", "paused": True})
                rpc_mock.assert_not_called()

            # Launching a replacement on the same port invalidates the stale "old" entry.
            calls = []

            def fake_rpc(method, params=None, timeout=10.0, port=15702):
                calls.append((method, port))
                if len(calls) == 1:
                    raise ConnectionRefusedError("port free before launch")
                return {"area": "test"}

            with (
                patch.object(paragon_mcp, "rpc", side_effect=fake_rpc),
                patch.object(paragon_mcp.subprocess, "Popen", return_value=new_proc),
            ):
                res = paragon_mcp.launch({"instance": "new", "exe": exe, "port": 15702})

            self.assertTrue(res["launched"], res)
            self.assertNotIn("old", paragon_mcp.instances({})["instances"])
            with patch.object(paragon_mcp, "rpc") as rpc_mock:
                with self.assertRaisesRegex(RuntimeError, "no Paragon 'old'"):
                    paragon_mcp.forward("paragon/pause")({"instance": "old", "paused": True})
                rpc_mock.assert_not_called()
                # Live replacement still receives commands.
                paragon_mcp.forward("paragon/pause")({"instance": "new", "paused": True})
                rpc_mock.assert_called_once_with("paragon/pause", {"paused": True}, port=15702)

    def test_stop_does_not_rpc_already_exited_process(self):
        dead = FakeProcess(pid=303, returncode=0)
        with patch.object(paragon_mcp, "rpc") as rpc_mock:
            paragon_mcp.stop({"process": dead, "port": 15702})
            rpc_mock.assert_not_called()

    # #50: env.PARAGON_REMOTE override must stay consistent with polled port or be rejected on conflict.
    def test_env_paragon_remote_sets_polled_port_when_port_omitted(self):
        with tempfile.TemporaryDirectory() as root:
            exe = self._make_fake_exe(root)
            proc = FakeProcess(pid=404, returncode=None)
            polled_ports = []

            def fake_rpc(method, params=None, timeout=10.0, port=15702):
                polled_ports.append(port)
                if len(polled_ports) == 1:
                    raise ConnectionRefusedError("port free before launch")
                return {"ok": True}

            with (
                patch.object(paragon_mcp, "rpc", side_effect=fake_rpc),
                patch.object(paragon_mcp.subprocess, "Popen", return_value=proc) as popen_mock,
            ):
                res = paragon_mcp.launch({"exe": exe, "env": {"PARAGON_REMOTE": "15799"}})

            self.assertTrue(res["launched"], res)
            self.assertEqual(res["port"], 15799)
            self.assertEqual(polled_ports, [15799, 15799])
            self.assertEqual(popen_mock.call_args.kwargs["env"]["PARAGON_REMOTE"], "15799")
            self.assertEqual(paragon_mcp.instances({})["instances"]["main"]["port"], 15799)

    def test_bad_remote_ports_are_rejected_before_launch(self):
        with tempfile.TemporaryDirectory() as root:
            exe = self._make_fake_exe(root)
            cases = [({"port": 15702}, "15799", "conflicting")]
            cases.extend(({}, bad, "invalid") for bad in ("not-a-port", "", "0", "70000", True))
            for args, value, reason in cases:
                with self.subTest(value=value), patch.object(paragon_mcp.subprocess, "Popen") as popen:
                    res = paragon_mcp.launch({"exe": exe, **args, "env": {"PARAGON_REMOTE": value}})
                    self.assertFalse(res["launched"])
                    self.assertIn(reason, res["why"])
                    popen.assert_not_called()

    # #53: platform executable suffix and distinguishing missing binary from missing remote feature.
    def test_default_exe_uses_platform_suffix(self):
        for platform, binary in [("darwin", "paragon"), ("linux", "paragon"), ("win32", "paragon.exe")]:
            with self.subTest(platform=platform):
                self.assertEqual(paragon_mcp.default_exe("/repo", platform=platform),
                                 os.path.join("/repo", "target", "debug", binary))

    def test_launch_distinguishes_missing_binary_from_missing_remote_feature(self):
        with tempfile.TemporaryDirectory() as wt:
            missing = paragon_mcp.launch({"worktree": wt})
            self.assertFalse(missing["launched"])
            self.assertIn("does not exist", missing["why"])
            self.assertNotIn("no remote control", missing["why"])
            if not sys.platform.startswith(("win", "cygwin", "msys")):
                self.assertNotIn("paragon.exe", missing["why"])

            self._make_fake_exe(wt, with_remote=False)
            no_remote = paragon_mcp.launch({"worktree": wt})
            self.assertFalse(no_remote["launched"])
            self.assertIn("no remote control", no_remote["why"])


class Screenshot(unittest.TestCase):
    def setUp(self):
        self.saved_state = (dict(paragon_mcp.state["games"]), paragon_mcp.state["last"], paragon_mcp.state["id"])
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.addCleanup(self._restore_state)
        paragon_mcp.state["games"] = {
            "main": {"process": FakeProcess(pid=505, returncode=None), "port": 15702, "exe": "paragon", "root": self.folder.name}
        }
        paragon_mcp.state["last"] = "main"

    def _restore_state(self):
        paragon_mcp.state["games"], paragon_mcp.state["last"], paragon_mcp.state["id"] = self.saved_state

    # #49: failed RPC or timeout must preserve any existing file at destination path.
    def test_capture_failure_preserves_existing_image_and_cleans_up_partial_file(self):
        dest = os.path.join(self.folder.name, "shot.png")
        for reason, contents in [("disconnected", b"partial"), ("not written in time", None),
                                 ("not written in time", b"")]:
            with self.subTest(reason=reason, contents=contents):
                with open(dest, "wb") as f:
                    f.write(b"previous-png-bytes")

                def fake_rpc(method, params=None, port=15702):
                    if contents is not None:
                        with open(params["path"], "wb") as partial:
                            partial.write(contents)
                    if reason == "disconnected":
                        raise RuntimeError(reason)
                    return {"path": params["path"]}

                with (
                    patch.object(paragon_mcp, "rpc", side_effect=fake_rpc) as rpc,
                    patch.object(paragon_mcp.time, "time", side_effect=[0.0, 20.0]),
                    self.assertRaisesRegex(RuntimeError, reason),
                ):
                    paragon_mcp.screenshot({"path": dest})
                rpc.assert_called_once()
                tmp = rpc.call_args.args[1]["path"]
                self.assertNotEqual(tmp, dest)
                self.assertTrue(os.path.isabs(tmp))
                self.assertTrue(tmp.endswith(".png"))
                self.assertFalse(os.path.exists(tmp))
                with open(dest, "rb") as f:
                    self.assertEqual(f.read(), b"previous-png-bytes")

    def test_success_writes_absolute_sibling_and_atomically_replaces_destination(self):
        dest = os.path.join(self.folder.name, "sub", "shot.png")
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(dest, "wb") as f:
            f.write(b"old-image")
        def fake_rpc(method, params=None, port=15702):
            tmp = params["path"]
            with open(tmp, "wb") as f:
                f.write(b"new-image")
            return {"path": tmp}

        with (
            patch.object(paragon_mcp, "rpc", side_effect=fake_rpc) as rpc,
            patch.object(paragon_mcp.time, "sleep"),
        ):
            res = paragon_mcp.screenshot({"path": dest})

        self.assertEqual(res["path"], os.path.abspath(dest))
        rpc.assert_called_once()
        tmp = rpc.call_args.args[1]["path"]
        self.assertTrue(os.path.isabs(tmp))
        self.assertEqual(os.path.dirname(tmp), os.path.dirname(os.path.abspath(dest)))
        self.assertFalse(os.path.exists(tmp))
        with open(dest, "rb") as f:
            self.assertEqual(f.read(), b"new-image")


if __name__ == "__main__":
    unittest.main()
