// The script the player puts at the head of every movie's first frame (paragon-gui, bridge.rs). Compiled to bridge.bin
// by tools/bridge_as.py (FFDec's ActionScript 2 compiler); change this file and rerun that tool, then commit both.
//
// It stands in for what the engine does to a Scaleform movie view that Ruffle gives an embedder no way to do:
//   - SetVariable, GetVariable and Invoke (the engine's calls in), as ExternalInterface callbacks;
//   - the answer to an fscommand, read by the game's script as _root.fsc_retval and fsc_retval2, as properties that ask
//     the host;
//   - Scaleform's Mouse extensions: Mouse.LEFT, RIGHT and MIDDLE, Mouse.getTopMostEntity, and the engine's own mouse
//     events (a button number, +4 for a double click) sent to the listeners.

// The script runs once per movie. A movie whose scene is a frame label (the options screen's tabs) goes back to its first frame
// on a tab revisited, and this script with it: the wrappers below would wrap themselves (ExternalInterface.call calling itself,
// until the stack runs out and the calling function stops silently: a tab revisited came back half set up).
if(_global.daoBridge != true)
{
_global.daoBridge = true;
ASSetPropFlags(flash.external.ExternalInterface, ["call"], 0, 4);
var nativeCall = flash.external.ExternalInterface.call;
flash.external.ExternalInterface.call = function()
{
   var r = nativeCall.apply(flash.external.ExternalInterface, arguments);
   // The engine's GetAbilityAttributes sets this variable of the movie rather than returning it, and sets nothing for a
   // path naming no ability (0x00714570: void return, _root.ReturnedAbilityAttributes written only when resolved).
   if(arguments[0] == "GetAbilityAttributes")
   {
      if(r != undefined)
      {
         _root.ReturnedAbilityAttributes = r;
      }
      return undefined;
   }
   return r;
};

flash.external.ExternalInterface.addCallback("daoSet", null, function(p, v)
{
   set(p, v);
});
flash.external.ExternalInterface.addCallback("daoGet", null, function(p)
{
   return eval(p);
});
// GuiMovie::Invoke 0x00518850 hands GFxMovieRoot::Invoke 0x00956E80 its argument count, which pushes, calls with and
// drops exactly that many: the method is applied to the arguments given, no more (a push of one appends one).
flash.external.ExternalInterface.addCallback("daoInvoke", null, function(o, m)
{
   var t = eval(o);
   var args = arguments.slice(2);
   return t[m].apply(t, args);
});
// Parameterized equivalent of `MovieUtils.UpdateAllLayouts()` that preserves a caller-supplied `SceneManager.SetSafeZone`
// ratio (e.g. `0.85` for console HUD/screens) instead of hardcoding `1`.
flash.external.ExternalInterface.addCallback("daoUpdateLayouts", null, function(safeZone)
{
   if(SceneManager != undefined && SceneManager.SetSafeZone != undefined)
   {
      SceneManager.SetSafeZone(safeZone);
   }
   if(_root.UpdateLayout)
   {
      _root.UpdateLayout();
   }
   if(MovieUtils != undefined && MovieUtils.ForAllDescendants != undefined)
   {
      MovieUtils.ForAllDescendants(_root, function(mc)
      {
         if(mc.UpdateLayout)
         {
            mc.UpdateLayout();
         }
      });
   }
});
// Locates a named MovieClip anywhere under `_root` (including inside unnamed container sprites such as
// `newgame.gfx` and `startmenu2.gfx` `ModuleList`) and returns its dot-path string, or null if absent.
flash.external.ExternalInterface.addCallback("daoFindClip", null, function(name)
{
   var queue = [_root];
   var fallback = null;
   var head = 0;
   while(head < queue.length)
   {
      var mc = queue[head++];
      for(var k in mc)
      {
         var child = mc[k];
         if(typeof child == "movieclip" && child._parent == mc)
         {
            if(child._name == name)
            {
               if(child._visible != false)
               {
                  return String(child);
               }
               if(fallback == null)
               {
                  fallback = String(child);
               }
            }
            queue.push(child);
         }
      }
   }
   return fallback;
});
// Returns unique dot-path strings of direct child MovieClips under `path`.
// Deduplicates paths because `swapDepths` (used by `Behaviour.SelectableItemContainer.SelectionChanged`
// in `startmenu2.gfx` `ModuleList`) can cause `for..in` to enumerate a moved clip twice.
flash.external.ExternalInterface.addCallback("daoChildClips", null, function(path)
{
   var p = eval(path);
   var out = [];
   var seen = new Object();
   if(typeof p == "movieclip")
   {
      for(var k in p)
      {
         var child = p[k];
         if(typeof child == "movieclip" && child._parent == p)
         {
            var cp = String(child);
            if(seen["$" + cp] == undefined)
            {
               seen["$" + cp] = true;
               out.push(cp);
            }
         }
      }
   }
   return out;
});
// Coalesces repeated `SynchronizeList` calls targeting the same `OptimizedList` instance during a single
// `TokenManager.PerformBatchTokenReplacements` batch (e.g. `PartyBackpackView` + 17 `Equipment.*` observers
// firing together in `gp_inventory`, `gp_store`, `gp_crafting`, `gp_itemupgrade`), running one full sync per
// list at the end of the batch instead of 18x redundant full list rebuilds and `img://` reloads.
_global.__daoQueueSync = function(list, fn, bForce)
{
   var pending = _global.__daoPendingSyncs;
   for(var i = 0; i < pending.length; i++)
   {
      if(pending[i].list == list)
      {
         if(bForce)
         {
            pending[i].force = true;
         }
         return;
      }
   }
   pending.push({list: list, fn: fn, force: Boolean(bForce)});
};
flash.external.ExternalInterface.addCallback("daoDeliverTokens", null, function()
{
   if(TokenManager == undefined || TokenManager.PerformBatchTokenReplacements == undefined)
   {
      return;
   }
   var optProto = SharedLibrary != undefined && SharedLibrary.OptimizedList != undefined ? SharedLibrary.OptimizedList.prototype : null;
   var pilProto = PlayerItemList != undefined ? PlayerItemList.prototype : null;
   if(optProto != null && typeof optProto.SynchronizeList == "function" && optProto.__daoOrigSync == undefined)
   {
      optProto.__daoOrigSync = optProto.SynchronizeList;
      optProto.SynchronizeList = function(bForce)
      {
         if(_global.__daoTokenBatchDepth > 0)
         {
            _global.__daoQueueSync(this, optProto.__daoOrigSync, bForce);
            return;
         }
         return optProto.__daoOrigSync.call(this, bForce);
      };
   }
   if(pilProto != null && pilProto.hasOwnProperty("SynchronizeList") && typeof pilProto.SynchronizeList == "function" && pilProto.__daoOrigSync == undefined)
   {
      pilProto.__daoOrigSync = pilProto.SynchronizeList;
      pilProto.SynchronizeList = function(bForce)
      {
         if(_global.__daoTokenBatchDepth > 0)
         {
            _global.__daoQueueSync(this, pilProto.__daoOrigSync, bForce);
            return;
         }
         return pilProto.__daoOrigSync.call(this, bForce);
      };
   }
   if(_global.__daoTokenBatchDepth == undefined)
   {
      _global.__daoTokenBatchDepth = 0;
   }
   var isOuter = _global.__daoTokenBatchDepth == 0;
   if(isOuter)
   {
      _global.__daoPendingSyncs = [];
   }
   _global.__daoTokenBatchDepth++;
   TokenManager.PerformBatchTokenReplacements();
   _global.__daoTokenBatchDepth--;
   if(isOuter)
   {
      var pending = _global.__daoPendingSyncs;
      _global.__daoPendingSyncs = null;
      for(var i = 0; i < pending.length; i++)
      {
         var entry = pending[i];
         entry.fn.call(entry.list, entry.force);
      }
   }
});

// An fscommand's answer: GuiMovie::SetFSCommandReturnValue 0x00518830 writes _root.fsc_retval (and fsc_retval2) as an
// ordinary variable, which a read (GFxMovieRoot::GetVariable 0x00954AD0) leaves as it is. The host's answer, made while
// the movie runs, waits in the host until the next read moves it into the variable; a write of the script's own (it
// clears the variable before a call) drops an answer not yet read, the write being the later of the two. The host
// answers undefined for no answer waiting, so an answer of null is one.
_root.addProperty("fsc_retval", function()
{
   var r = flash.external.ExternalInterface.call("daoRetval");
   if(r !== undefined)
   {
      _root.__fsc_retval = r;
   }
   return _root.__fsc_retval;
}, function(v)
{
   flash.external.ExternalInterface.call("daoRetval");
   _root.__fsc_retval = v;
});
_root.addProperty("fsc_retval2", function()
{
   var r = flash.external.ExternalInterface.call("daoRetval2");
   if(r !== undefined)
   {
      _root.__fsc_retval2 = r;
   }
   return _root.__fsc_retval2;
}, function(v)
{
   flash.external.ExternalInterface.call("daoRetval2");
   _root.__fsc_retval2 = v;
});

// Key.isDown and Key.isToggled read the movie root's keyboard state (GFxKeyboardState), which the host keeps: a loss of
// focus resets it (OnMovieFocus 0x0094EAB0, ResetState 0x009B3C00) with no key released to the listeners, and a toggle
// is the event's modifier byte, not a flip on each press of its key as Ruffle's is.
ASSetPropFlags(Key, ["isDown", "isToggled"], 0, 4);
Key.isDown = function(code)
{
   return flash.external.ExternalInterface.call("daoKeyDown", code);
};
Key.isToggled = function(code)
{
   return flash.external.ExternalInterface.call("daoKeyToggled", code);
};

// Scaleform's Mouse constants (GASMouseCtorFunction::GetMember 0x009BFB40): 1-based button IDs
// (LEFT = 1, RIGHT = 2, MIDDLE = 3; double-click adds 4 -> 5, 6, 7) and cursor shape constants.
Mouse.LEFT = 1;
Mouse.RIGHT = 2;
Mouse.MIDDLE = 3;
Mouse.ARROW = 0;
Mouse.HAND = 1;
Mouse.IBEAM = 2;

// Scaleform's text fields have no `restrict`: the exe's GFx names every other TextField property (maxChars, condenseWhite,
// caretIndex, ...) and not that one, so a movie's `restrict = "^ /t"` (creation's name field, the popups' and the screenshots'
// text) is a plain member there, and the engine's own filter (FilterKeyboardInput) is what refuses characters. Flash's, and
// Ruffle's, refuses a lower-case t and puts the upper case in its place (a name typed "Tester" came out "TesTer", #165): the
// property is made a plain member, as in the game.
TextField.prototype.addProperty("restrict", function()
{
   return this.__daoRestrict;
}, function(v)
{
   this.__daoRestrict = v;
});

// Whether a clip has any mouse button handler defined on it (ignoring `enabled`, used by `daoOver` so disabled/greyed
// slots still block 3D world clicks, #278).
_global.daoHasHandlers = function(mc)
{
   return typeof mc.onPress == "function" || typeof mc.onRelease == "function" || typeof mc.onReleaseOutside == "function" || typeof mc.onRollOver == "function" || typeof mc.onRollOut == "function" || typeof mc.onDragOver == "function" || typeof mc.onDragOut == "function";
};
_global.daoIsChild = function(c, mc, k)
{
   return (typeof c == "movieclip" || c instanceof TextField || c instanceof Button) && c._parent == mc && c._name == k;
};

// Every child (MovieClip, Button, TextField) `mc` holds, each once. A name reaches only the lowest-depth child that bears
// it (Flash's and Ruffle's lookup), while `for in` lists a child's name once for each child that bears it; Scaleform's
// pick walks the display list itself and meets every child. So a name listed more than once is looked up again with the
// children already found under it renamed for the moment, and their names are put back. The Fade map's pin (fademap.gfx,
// fadeButton_m) is such a clip: its unlock animation places the unlocked Button_mc at depth 5 over the locked Button_mc
// at depth 1, fading out, and stops at frame 30 with both, so a pick by name met only the faded-out locked one where
// Ruffle's own pick (the left button's onPress) meets the unlocked one's HitArea_mc (qa/mage issue 4).
_global.daoChildren = function(mc)
{
   var count = new Object();
   var names = new Array();
   for(var k in mc)
   {
      var c = mc[k];
      if(_global.daoIsChild(c, mc, k))
      {
         if(count["$" + k] == undefined)
         {
            count["$" + k] = 0;
            names.push(k);
         }
         count["$" + k]++;
      }
   }
   var kids = new Array();
   for(var i = 0; i < names.length; i++)
   {
      var n = names[i];
      if(count["$" + n] == 1)
      {
         kids.push(mc[n]);
         continue;
      }
      var same = new Array();
      for(var j = 0; j < count["$" + n]; j++)
      {
         var s = mc[n];
         if(!_global.daoIsChild(s, mc, n))
         {
            break;
         }
         same.push(s);
         s._name = "__daoChildren" + j;
      }
      for(var m = 0; m < same.length; m++)
      {
         same[m]._name = n;
         kids.push(same[m]);
      }
   }
   return kids;
};

// Dot-separated target path matching GFxCharacterHandle::GetNamePath (0x0097B880): "_level0.foo.bar" or null.
_global.daoNamePath = function(t)
{
   if(t == null)
   {
      return null;
   }
   if(typeof t == "movieclip")
   {
      return String(t);
   }
   var p = t._target;
   if(typeof p == "string" && p.length > 0)
   {
      return p == "/" ? "_level0" : "_level0" + p.split("/").join(".");
   }
   return String(t);
};
_global.daoMousePos = function()
{
   var pt = {x: _root._xmouse, y: _root._ymouse};
   _root.localToGlobal(pt);
   return {x: Math.floor(pt.x + 0.5), y: Math.floor(pt.y + 0.5)};
};

// Scaleform's Mouse listeners (GFxMovieRoot::Advance 0x00959590, GASMouseCtorFunction::NotifyListeners 0x009C0300):
// Plain left down/up come through Ruffle's own queued NotifyListeners (after hover pick and BEFORE onPress/onRelease,
// preserving #497) with button == undefined, which this wrapper promotes to Scaleform's (Mouse.LEFT, target, 0, x, y).
// Right, middle, and double-click buttons (+4 -> 5, 6, 7) arrive through daoMouse(kind, buttonId).
_global.daoListeners = new Array();
var nativeAddListener = Mouse.addListener;
var nativeRemoveListener = Mouse.removeListener;
Mouse.addListener = function(l)
{
   for(var i = 0; i < _global.daoListeners.length; i++)
   {
      if(_global.daoListeners[i].target == l)
      {
         return true;
      }
   }
   var w = new Object();
   w.target = l;
   w.onMouseMove = function()
   {
      var pos = _global.daoMousePos();
      this.target.onMouseMove(0, pos.x, pos.y);
   };
   w.onMouseWheel = function(delta, target)
   {
      var pos = _global.daoMousePos();
      var top = target != undefined ? target : _global.daoNamePath(Mouse.getTopMostEntity(true));
      this.target.onMouseWheel(delta, top, 0, pos.x, pos.y);
   };
   w.onMouseDown = function(button, target, mouseIndex, x, y)
   {
      if(button == undefined)
      {
         var pos = _global.daoMousePos();
         var top = _global.daoNamePath(Mouse.getTopMostEntity(true));
         if(_global.daoTrace == true && _global.daoListeners[0] == this)
         {
            trace("mouse onMouseDown " + Mouse.LEFT + " on " + Mouse.getTopMostEntity(false)._target + " (any shape: " + Mouse.getTopMostEntity(true)._target + ")");
         }
         this.target.onMouseDown(Mouse.LEFT, top, 0, pos.x, pos.y);
      }
      else
      {
         this.target.onMouseDown(button, target, mouseIndex, x, y);
      }
   };
   w.onMouseUp = function(button, target, mouseIndex, x, y)
   {
      if(button == undefined)
      {
         var pos = _global.daoMousePos();
         var top = _global.daoNamePath(Mouse.getTopMostEntity(true));
         if(_global.daoTrace == true && _global.daoListeners[0] == this)
         {
            trace("mouse onMouseUp " + Mouse.LEFT + " on " + Mouse.getTopMostEntity(false)._target + " (any shape: " + Mouse.getTopMostEntity(true)._target + ")");
         }
         this.target.onMouseUp(Mouse.LEFT, top, 0, pos.x, pos.y);
      }
      else
      {
         this.target.onMouseUp(button, target, mouseIndex, x, y);
      }
   };
   _global.daoListeners.push(w);
   return nativeAddListener.call(Mouse, w);
};
Mouse.removeListener = function(l)
{
   for(var i = 0; i < _global.daoListeners.length; i++)
   {
      if(_global.daoListeners[i].target == l)
      {
         var w = _global.daoListeners[i];
         _global.daoListeners.splice(i, 1);
         return nativeRemoveListener.call(Mouse, w);
      }
   }
   return false;
};
// kind: "onMouseDown" or "onMouseUp"; button: Scaleform 1-based button ID (1 left, 2 right, 3 middle, +4 double click).
flash.external.ExternalInterface.addCallback("daoMouse", null, function(kind, button)
{
   var pos = _global.daoMousePos();
   var top = _global.daoNamePath(Mouse.getTopMostEntity(true));
   if(_global.daoTrace == true)
   {
      trace("mouse " + kind + " " + button + " on " + Mouse.getTopMostEntity(false)._target + " (any shape: " + Mouse.getTopMostEntity(true)._target + ")");
   }
   var ls = _global.daoListeners.slice();
   for(var i = 0; i < ls.length; i++)
   {
      ls[i][kind](button, top, 0, pos.x, pos.y);
   }
});
// Whether the mouse is over the movie's interface, for the host to know the click is the interface's. The engine's
// MouseOverInterface (0x00511420) is the manager's list of the movies in which the view's HitTest (0x00515560: vtable +0xA4, type 3,
// GFxMovie::HitTest_ShapesNoInvisible) found a visible shape under the cursor: any shape, not only a clip with a handler, so the
// gaps between a bar's slots and a slot that takes no click (greyed) are the interface's too (#278). Here a shape counts when it
// is of a control (the clip, or the one it is in, has a handler or a child with one: a slot's icon holds its hit area): Flash's
// hitTest ignores the masks and Scaleform's pick does not, and a picture masked to the minimap's circle would take the screen.
flash.external.ExternalInterface.addCallback("daoOver", null, function()
{
   var t = Mouse.getTopMostEntity(true);
   if(t instanceof Button)
   {
      return true;
   }
   if(t instanceof TextField)
   {
      if(t.type == "input")
      {
         return true;
      }
      t = t._parent;
   }
   for(var n = 0; n < 2 && t != null && t != _root; n++)
   {
      if(_global.daoHasHandlers(t))
      {
         return true;
      }
      var held = _global.daoChildren(t);
      for(var k = 0; k < held.length; k++)
      {
         if(held[k] instanceof Button || _global.daoHasHandlers(held[k]))
         {
            return true;
         }
      }
      t = t._parent;
   }
   return false;
});

// Scaleform truncates numeric frame targets and starts at frame 1 for zero or below (#356).
// Ruffle treats a fractional target as a label path. Inventory.UpdateCapacity passes a fraction
// of the timeline length directly, so e.g. 52/70 * 100 must select frame 74. Keep labels intact.
var scaleformFrame = function(frame)
{
   if(typeof frame == "number")
   {
      return frame < 1 ? 1 : Math.floor(frame);
   }
   return frame;
};
var nativeGotoAndStop = MovieClip.prototype.gotoAndStop;
MovieClip.prototype.gotoAndStop = function(frame)
{
   return nativeGotoAndStop.call(this, scaleformFrame(frame));
};
var nativeGotoAndPlay = MovieClip.prototype.gotoAndPlay;
MovieClip.prototype.gotoAndPlay = function(frame)
{
   return nativeGotoAndPlay.call(this, scaleformFrame(frame));
};
// A picture of a file on disk (a save's screenshot) is named `img://FILE:<path>?...` or `imgps://FILE:<path>?...`,
// which is no URL Ruffle can read (the colon after the host). Rewrite case-insensitively with percent-escaping into
// `img://file/<escaped>` or `imgps://file/<escaped>`, which the host reads as the engine does (0x00516A20).
var rewriteFileUrl = function(url)
{
   if(typeof url == "string")
   {
      var low = url.toLowerCase();
      if(low.substr(0, 11) == "img://file:")
      {
         return "img://file/" + escape(url.substr(11));
      }
      if(low.substr(0, 13) == "imgps://file:")
      {
         return "imgps://file/" + escape(url.substr(13));
      }
   }
   return url;
};
var nativeLoadMovie = MovieClip.prototype.loadMovie;
MovieClip.prototype.loadMovie = function(url, method)
{
   return nativeLoadMovie.call(this, rewriteFileUrl(url), method);
};
var nativeLoadClip = MovieClipLoader.prototype.loadClip;
MovieClipLoader.prototype.loadClip = function(url, target)
{
   return nativeLoadClip.call(this, rewriteFileUrl(url), target);
};
}
