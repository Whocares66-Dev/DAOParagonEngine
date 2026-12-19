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
// What the host answers an empty (or blank) string with arrives from Ruffle as the string "null" in a movie of SWF 8 or
// below (it does as Flash Player does), where the engine's own answer is the empty string: the host marks such values
// (scalars, arrays, and object fields) with a leading character 1, which is stripped recursively here.
var daoUnmark = function(v)
{
   if(typeof v == "string")
   {
      return v.charCodeAt(0) == 1 ? v.substr(1) : v;
   }
   if(v instanceof Array)
   {
      for(var i = 0; i < v.length; i++)
      {
         v[i] = daoUnmark(v[i]);
      }
      return v;
   }
   if(typeof v == "object" && v != null && !(v instanceof TextField) && !(v instanceof Button))
   {
      for(var k in v)
      {
         if(v.hasOwnProperty(k))
         {
            v[k] = daoUnmark(v[k]);
         }
      }
   }
   return v;
};
// Wrap ExternalCommands.AdvanceFrame so it flushes queued actions synchronously via daoAdvanceFrame
// (matching GuiFSCommand::AdvanceFrame 0x0051CCC0, whose count of them the player keeps). The movie's own fscommand is
// still sent and the host does nothing with it.
var daoWrapAdvanceFrame = function()
{
   var ec = _global.ExternalCommands;
   if(ec != undefined && typeof ec.AdvanceFrame == "function" && ec.AdvanceFrame.__daoWrapped != true)
   {
      var nativeAdvance = ec.AdvanceFrame;
      var wrapped = function()
      {
         nativeAdvance.apply(ec, arguments);
         flash.external.ExternalInterface.call("daoAdvanceFrame");
      };
      wrapped.__daoWrapped = true;
      ec.AdvanceFrame = wrapped;
   }
};
ASSetPropFlags(flash.external.ExternalInterface, ["call"], 0, 4);
var nativeCall = flash.external.ExternalInterface.call;
flash.external.ExternalInterface.call = function()
{
   var r = daoUnmark(nativeCall.apply(flash.external.ExternalInterface, arguments));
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
   set(p, daoUnmark(v));
});
flash.external.ExternalInterface.addCallback("daoGet", null, function(p)
{
   return eval(p);
});
// GuiMovie::Invoke 0x00518850 hands GFxMovieRoot::Invoke 0x00956E80 its argument count, which pushes, calls with and
// drops exactly that many: the method is applied to the arguments given, no more (a push of one appends one).
flash.external.ExternalInterface.addCallback("daoInvoke", null, function(o, m)
{
   if(o == "_root" && m == "StartSceneFromGame")
   {
      daoWrapAdvanceFrame();
   }
   var t = eval(o);
   var args = arguments.slice(2);
   for(var i = 0; i < args.length; i++)
   {
      args[i] = daoUnmark(args[i]);
   }
   return t[m].apply(t, args);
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
// Whether a clip actively handles mouse input (respecting `enabled != false`, as Scaleform's IsMouseEnabled does).
_global.daoHandles = function(mc)
{
   if(mc instanceof Button)
   {
      return mc.enabled !== false;
   }
   if(mc instanceof TextField)
   {
      return mc.type == "input" || mc.selectable == true;
   }
   return mc.enabled !== false && _global.daoHasHandlers(mc);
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

// Whether a shape of a Button is under a point (in stage pixels). A Button has no hitTest of its own, and its _x and _y are its
// registration point, which its shapes need not start at (a centred button's lie round it): its rectangle is not _x to
// _x + _width. Its parent's hitTest tests its shapes, with everything else the parent holds. So the button is moved in its
// parent, to the right of all the parent holds and of the point, and the parent is asked at the point moved as far (`alone`):
// only the button's shapes are there. A mask of the parent's does not move with the button, so one under a mask is not found
// there; it is hit as well where the parent's answer at the point itself (`held`) is lost with the button moved away.
_global.daoButtonHit = function(b, x, y)
{
   var p = b._parent;
   var held = p.hitTest(x, y, true);
   var pt = {x: x, y: y};
   p.globalToLocal(pt);
   var bounds = p.getBounds(p);
   var shift = bounds.xMax - Math.min(pt.x, bounds.xMin) + 1;
   var far = {x: pt.x + shift, y: pt.y};
   p.localToGlobal(far);
   var bx = b._x;
   b._x = bx + shift;
   var alone = p.hitTest(far.x, far.y, true);
   var without = p.hitTest(x, y, true);
   b._x = bx;
   return alone || held && !without;
};

// The topmost clip at a point (in stage pixels) under `mc`, as Scaleform's pick finds it (HitTest_ShapesNoInvisible): only a
// visible shape counts, of a clip that is visible and not hitTestDisable (the extension MovieUtils.HideMovie and DisableHitTest
// set, which Flash and Ruffle do not know), nor in one that is. The answer is {top, hit}: `top` the topmost clip, its children
// first, the highest depth first, then `mc`, with `all` false only a clip that takes the mouse; `hit` whether a visible shape of
// `mc` or of its visible children is under the point, so a clip with no handler of its own still makes its parent hit (a
// button's graphic). Shape-testing the parent before descending (`mc.hitTest(x, y, true)`) skips clips whose shapes miss the
// point or are clipped out by an ancestor's timeline (`clip_depth`) or `setMask` mask (such as `minimap.gfx`'s giant
// `MapImage_mc` behind its circular mask).
_global.daoPick = function(mc, all, x, y)
{
   if(!mc._visible || mc.hitTestDisable == true)
   {
      return {top: null, hit: false};
   }
   if(mc instanceof TextField || mc instanceof Button)
   {
      var leafHit;
      if(mc instanceof Button)
      {
         leafHit = _global.daoButtonHit(mc, x, y);
      }
      else
      {
         // A text field's shape is its rectangle, and its _x and _y are that rectangle's corner whatever its registration
         // point (Flash and Ruffle offset them by the text's bounds).
         var pt = {x: x, y: y};
         mc._parent.globalToLocal(pt);
         leafHit = pt.x >= mc._x && pt.x <= mc._x + mc._width && pt.y >= mc._y && pt.y <= mc._y + mc._height;
      }
      if(leafHit && (all || _global.daoHandles(mc)))
      {
         return {top: mc, hit: true};
      }
      return {top: null, hit: leafHit};
   }
   var hasHitArea = mc.hitArea != null && typeof mc.hitArea.hitTest == "function";
   var haHit = hasHitArea ? mc.hitArea.hitTest(x, y, true) : false;
   if(!haHit && !mc.hitTest(x, y, true))
   {
      return {top: null, hit: false};
   }
   var kids = new Array();
   var held = _global.daoChildren(mc);
   for(var h = 0; h < held.length; h++)
   {
      kids.push({d: held[h].getDepth(), c: held[h]});
   }
   kids.sort(function(a, b)
   {
      return b.d - a.d;
   });
   var hit = false;
   for(var i = 0; i < kids.length; i++)
   {
      var r = _global.daoPick(kids[i].c, all, x, y);
      if(r.top != null)
      {
         return r;
      }
      hit = hit || r.hit;
   }
   if(!hit && mc != _root)
   {
      if(hasHitArea)
      {
         hit = haHit;
      }
      else
      {
         // `mc`'s own shapes (the root's never count): Flash's hitTest counts every child's shapes, a hidden one's and one under a hidden or
         // hitTestDisable clip deeper down included (the popup layer's empty tutorial box, whose hidden text is two levels
         // under it, covered the start menu's lower buttons; the store's sort picker's hidden overlay took every click, #148).
         // The children, already answered above, are moved away while `mc` is tested, then put back.
         var moved = new Array();
         for(var j = 0; j < kids.length; j++)
         {
            var c = kids[j].c;
            if(typeof c.hitTest != "function" || c.hitTest(x, y, true))
            {
               moved.push(c);
               c._x += 1000000;
            }
         }
         hit = mc.hitTest(x, y, true);
         for(var m = 0; m < moved.length; m++)
         {
            moved[m]._x -= 1000000;
         }
      }
   }
   if(hit && mc != _root && (all || _global.daoHandles(mc)))
   {
      return {top: mc, hit: true};
   }
   return {top: null, hit: hit};
};
_global.daoTop = function(mc, all, x, y)
{
   return _global.daoPick(mc, all, x, y).top;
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

// Scaleform's: the topmost entity at the mouse, or at a point. The forms are (), (testAll), (x, y) and (x, y, testAll);
// testAll is true unless said (the clip holding the topmost shape), with false the nearest clip with a mouse handler
// that holds it.
Mouse.getTopMostEntity = function(a, b, c)
{
   var testAll = true;
   var pt;
   if(typeof a == "number")
   {
      pt = {x: a, y: b};
      if(c != undefined)
      {
         testAll = c;
      }
   }
   else
   {
      if(a != undefined)
      {
         testAll = a;
      }
      pt = {x: _root._xmouse, y: _root._ymouse};
      _root.localToGlobal(pt);
   }
   return _global.daoTop(_root, testAll, pt.x, pt.y);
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
      var top = _global.daoNamePath(Mouse.getTopMostEntity(true));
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
// The path of the topmost entity at the mouse (all: any clip, else one that takes the mouse), for a test to see what the
// engine's Mouse.getTopMostEntity would answer.
flash.external.ExternalInterface.addCallback("daoTarget", null, function(all)
{
   var t = Mouse.getTopMostEntity(all == true);
   if(t == null)
   {
      return "";
   }
   return t._target;
});

// Whether a visible shape is under a point (the stage's, not the mouse's): the view's `HitTest(x, y, 3)`
// (GFxMovie::HitTest_ShapesNoInvisible) that `ScaleformManager::MoviesUnderPoint` 0x00515560 asks of each movie, with no mouse
// event sent to the movie to ask it.
flash.external.ExternalInterface.addCallback("daoHit", null, function(x, y)
{
   return Mouse.getTopMostEntity(x, y, true) != null;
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
daoWrapAdvanceFrame();
}
