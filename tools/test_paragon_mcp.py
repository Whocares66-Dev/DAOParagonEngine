"""paragon_compare (#84): python -m unittest tools/test_paragon_mcp.py (needs Pillow, as the tool does)."""

import os
import sys
import tempfile
import unittest
from unittest.mock import DEFAULT, call, patch

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import paragon_mcp  # noqa: E402

try:
    from PIL import Image
except ImportError:  # the tool itself refuses without it
    Image = None


class Equip(unittest.TestCase):
    def test_equip_uses_the_inventory_object_id(self):
        tools = paragon_mcp.handle({"id": 1, "method": "tools/list"})["result"]["tools"]
        tool = next(t for t in tools if t["name"] == "paragon_equip")
        fields = tool["inputSchema"]["properties"]
        self.assertEqual(fields["item"]["type"], "integer")
        args = {"tag": "player", "item": 40017, "slot": 4}
        with patch.object(paragon_mcp, "game", return_value={"port": 15702}), \
                patch.object(paragon_mcp, "rpc", return_value={"equipped": True}) as rpc:
            paragon_mcp.call(tool["name"], args)
            rpc.assert_called_once_with("paragon/equip", args, port=15702)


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

    def test_omitted_fov_uses_photocams_reported_fov(self):
        result = paragon_mcp.compare(self.view)
        self.endpoints["eluvian"].assert_any_call(
            "photocam_pose", {"eye": self.view["eye"], "lookAt": self.view["target"]}, port=8930,
        )
        self.endpoints["rpc"].assert_any_call(
            "paragon/camera", {"position": self.view["eye"], "target": self.view["target"], "fov": 42.5}, port=15702,
        )
        self.assertEqual(result["meanDifference"], [0.0, 0.0, 0.0])

    def test_explicit_fov_uses_photocams_clamped_fov(self):
        self.game_replies["photocam_pose"] = {"fovDegrees": 120}
        self.paragon_replies["paragon/camera"] = {"fov": 120}
        paragon_mcp.compare({**self.view, "fov": 150})
        self.endpoints["eluvian"].assert_any_call(
            "photocam_pose", {"eye": self.view["eye"], "lookAt": self.view["target"], "fovDegrees": 150}, port=8930,
        )
        self.endpoints["rpc"].assert_any_call(
            "paragon/camera", {"position": self.view["eye"], "target": self.view["target"], "fov": 120}, port=15702,
        )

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
    def test_the_pair_is_the_game_left_and_paragon_right_at_the_games_size(self):
        vanilla = Image.new("RGB", (160, 100), (200, 10, 10))
        paragon = Image.new("RGB", (320, 200), (10, 10, 200))
        pair, difference, mean = paragon_mcp.compose(vanilla, paragon)
        self.assertEqual(pair.size, (320, 100))
        self.assertEqual(difference.size, (160, 100))
        self.assertEqual(pair.getpixel((10, 50)), (200, 10, 10))
        self.assertEqual(pair.getpixel((170, 50)), (10, 10, 200))
        self.assertEqual([round(m) for m in mean], [190, 0, 190])

    def test_the_same_picture_differs_nowhere(self):
        picture = Image.new("RGB", (64, 40), (90, 120, 30))
        picture.putpixel((5, 5), (255, 255, 255))
        _, difference, mean = paragon_mcp.compose(picture, picture.copy(), (64, 40))
        self.assertEqual(difference.getbbox(), None)
        self.assertEqual(mean, [0.0, 0.0, 0.0])

    def test_a_difference_is_where_the_pictures_differ(self):
        vanilla = Image.new("RGB", (64, 40))
        paragon = vanilla.copy()
        paragon.putpixel((30, 20), (40, 0, 0))
        _, difference, _ = paragon_mcp.compose(vanilla, paragon)
        self.assertEqual(difference.getbbox(), (30, 20, 31, 21))
        self.assertEqual(difference.getpixel((30, 20)), (40, 0, 0))

    def test_another_aspect_is_refused(self):
        # The same vertical field of view shows a wider view in the wider window: the two cannot be differenced.
        with self.assertRaises(RuntimeError):
            paragon_mcp.compose(Image.new("RGB", (160, 100)), Image.new("RGB", (160, 90)))

    def test_a_given_size_is_both_pictures_size(self):
        pair, difference, _ = paragon_mcp.compose(Image.new("RGB", (160, 100)), Image.new("RGB", (320, 200)), (80, 50))
        self.assertEqual(pair.size, (160, 50))
        self.assertEqual(difference.size, (80, 50))


class FakeProcess:
    def __init__(self, pid=1234, returncode=None):
        self.pid = pid
        self.returncode = returncode
        self.terminated = False
        self.killed = False

    def poll(self):
        return self.returncode

    def wait(self, timeout=None):
        if self.returncode is None:
            self.returncode = 0
        return self.returncode

    def terminate(self):
        self.terminated = True
        self.returncode = -15

    def kill(self):
        self.killed = True
        self.returncode = -9


class LaunchAndInstances(unittest.TestCase):
    def setUp(self):
        self.saved_state = (dict(paragon_mcp.state["games"]), paragon_mcp.state["last"], paragon_mcp.state["id"])
        paragon_mcp.state["games"] = {}
        paragon_mcp.state["last"] = None
        self.addCleanup(self._restore_state)

    def _restore_state(self):
        paragon_mcp.state["games"], paragon_mcp.state["last"], paragon_mcp.state["id"] = self.saved_state

    def _make_fake_exe(self, root, with_remote=True, platform=None):
        exe = paragon_mcp.default_exe(root, platform=platform)
        os.makedirs(os.path.dirname(exe), exist_ok=True)
        with open(exe, "wb") as f:
            f.write(b"paragon/status" if with_remote else b"plain binary")
        return exe

    def test_remote_release_without_a_contiguous_status_method_name(self):
        with tempfile.TemporaryDirectory() as root:
            exe = self._make_fake_exe(root, with_remote=False)
            self.assertFalse(paragon_mcp.has_remote(exe))
            with open(exe, "ab") as f:
                f.write(b"PARAGON_REMOTE")
            self.assertTrue(paragon_mcp.has_remote(exe))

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
            self.assertNotIn("old", paragon_mcp.state["games"])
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
            self.assertEqual(paragon_mcp.state["games"]["main"]["port"], 15799)

    def test_conflicting_port_and_env_paragon_remote_is_rejected(self):
        with tempfile.TemporaryDirectory() as root:
            exe = self._make_fake_exe(root)
            with patch.object(paragon_mcp.subprocess, "Popen") as popen_mock:
                res = paragon_mcp.launch({"exe": exe, "port": 15702, "env": {"PARAGON_REMOTE": "15799"}})
            self.assertFalse(res["launched"])
            self.assertIn("conflicting", res["why"])
            popen_mock.assert_not_called()

    def test_invalid_env_paragon_remote_is_rejected(self):
        with tempfile.TemporaryDirectory() as root:
            exe = self._make_fake_exe(root)
            for bad in ("not-a-port", "", "0", "70000", True):
                with self.subTest(bad=bad), patch.object(paragon_mcp.subprocess, "Popen") as popen_mock:
                    res = paragon_mcp.launch({"exe": exe, "env": {"PARAGON_REMOTE": bad}})
                    self.assertFalse(res["launched"])
                    self.assertIn("invalid", res["why"])
                    popen_mock.assert_not_called()

    # #53: platform executable suffix and distinguishing missing binary from missing remote feature.
    def test_default_exe_uses_platform_suffix(self):
        self.assertTrue(paragon_mcp.default_exe("/repo", platform="darwin").endswith(os.path.join("target", "debug", "paragon")))
        self.assertTrue(paragon_mcp.default_exe("/repo", platform="linux").endswith(os.path.join("target", "debug", "paragon")))
        self.assertTrue(paragon_mcp.default_exe("/repo", platform="win32").endswith(os.path.join("target", "debug", "paragon.exe")))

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
    def test_failed_rpc_preserves_existing_image(self):
        dest = os.path.join(self.folder.name, "shot.png")
        with open(dest, "wb") as f:
            f.write(b"previous-png-bytes")
        with patch.object(paragon_mcp, "rpc", side_effect=RuntimeError("disconnected")):
            with self.assertRaisesRegex(RuntimeError, "disconnected"):
                paragon_mcp.screenshot({"path": dest})
        with open(dest, "rb") as f:
            self.assertEqual(f.read(), b"previous-png-bytes")

    def test_timeout_preserves_existing_image_and_leaves_no_temp_file(self):
        dest = os.path.join(self.folder.name, "shot.png")
        with open(dest, "wb") as f:
            f.write(b"previous-png-bytes")
        requested_paths = []

        def fake_rpc(method, params=None, port=15702):
            requested_paths.append(params["path"])
            return {"path": params["path"]}

        times = iter([0.0, 20.0])
        with (
            patch.object(paragon_mcp, "rpc", side_effect=fake_rpc),
            patch.object(paragon_mcp.time, "time", side_effect=lambda: next(times)),
        ):
            with self.assertRaisesRegex(RuntimeError, "not written in time"):
                paragon_mcp.screenshot({"path": dest})
        self.assertEqual(len(requested_paths), 1)
        self.assertNotEqual(requested_paths[0], dest)
        self.assertTrue(os.path.isabs(requested_paths[0]))
        self.assertTrue(requested_paths[0].endswith(".png"))
        self.assertFalse(os.path.exists(requested_paths[0]))
        with open(dest, "rb") as f:
            self.assertEqual(f.read(), b"previous-png-bytes")

    def test_success_writes_absolute_sibling_and_atomically_replaces_destination(self):
        dest = os.path.join(self.folder.name, "sub", "shot.png")
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        with open(dest, "wb") as f:
            f.write(b"old-image")
        requested = []

        def fake_rpc(method, params=None, port=15702):
            tmp = params["path"]
            requested.append(tmp)
            with open(tmp, "wb") as f:
                f.write(b"new-image")
            return {"path": tmp}

        with (
            patch.object(paragon_mcp, "rpc", side_effect=fake_rpc),
            patch.object(paragon_mcp.time, "sleep"),
        ):
            res = paragon_mcp.screenshot({"path": dest})

        self.assertEqual(res["path"], os.path.abspath(dest))
        self.assertEqual(len(requested), 1)
        self.assertTrue(os.path.isabs(requested[0]))
        self.assertEqual(os.path.dirname(requested[0]), os.path.dirname(os.path.abspath(dest)))
        self.assertFalse(os.path.exists(requested[0]))
        with open(dest, "rb") as f:
            self.assertEqual(f.read(), b"new-image")


if __name__ == "__main__":
    unittest.main()
