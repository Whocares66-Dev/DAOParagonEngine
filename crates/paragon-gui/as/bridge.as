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
// below (it does as Flash Player does), where the engine's own answer is the empty string: the host marks such an answer
// with a leading character 1, which is taken off here, in every movie's calls.
ASSetPropFlags(flash.external.ExternalInterface, ["call"], 0, 4);
var nativeCall = flash.external.ExternalInterface.call;
flash.external.ExternalInterface.call = function()
{
   var r = nativeCall.apply(flash.external.ExternalInterface, arguments);
   // The engine's GetAbilityAttributes sets this variable of the movie rather than answering it, and sets nothing for a
   // path naming no ability (0x00714570: the Invoke of _root.ReturnedAbilityAttributes only once the path resolves).
   if(arguments[0] == "GetAbilityAttributes" && r != undefined)
   {
      _root.ReturnedAbilityAttributes = r;
   }
   if(typeof r == "string" && r.charCodeAt(0) == 1)
   {
      return r.substr(1);
   }
   return r;
};

flash.external.ExternalInterface.addCallback("daoSet", null, function(p, v)
{
   // A blank string in a list (a token batch's values) arrives marked with a character 1: the empty string, as the engine gives it.
   if(v instanceof Array)
   {
      for(var i = 0; i < v.length; i++)
      {
         if(typeof v[i] == "string" && v[i].charCodeAt(0) == 1)
         {
            v[i] = v[i].substr(1);
         }
      }
   }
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
   return t[m].apply(t, arguments.slice(2));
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

// The movies' mouse listeners (GUI.Element's) are skipped unless these are defined, and read them as the engine's
// button numbers. Scaleform's cursor type constants match `Mouse.setCursorType` (`Element.as`).
Mouse.LEFT = 0;
Mouse.RIGHT = 1;
Mouse.MIDDLE = 2;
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

// Whether a clip takes the mouse: it has a handler of its own.
_global.daoHandles = function(mc)
{
   return typeof mc.onPress == "function" || typeof mc.onRelease == "function" || typeof mc.onReleaseOutside == "function" || typeof mc.onRollOver == "function" || typeof mc.onRollOut == "function" || typeof mc.onDragOver == "function";
};

// Every clip `mc` holds, each once. A name reaches only the lowest-depth child that bears it (Flash's and Ruffle's
// lookup), while `for in` lists a child's name once for each child that bears it; Scaleform's pick walks the display
// list itself and meets every child. So a name listed more than once is looked up again with the children already found
// under it renamed for the moment, and their names are put back. The Fade map's pin (fademap.gfx, fadeButton_m) is
// such a clip: its unlock animation places the unlocked Button_mc at depth 5 over the locked Button_mc at depth 1,
// fading out, and stops at frame 30 with both, so a pick by name met only the faded-out locked one where Ruffle's own
// pick (the left button's onPress) meets the unlocked one's HitArea_mc (qa/mage issue 4).
_global.daoChildren = function(mc)
{
   var count = new Object();
   var names = new Array();
   for(var k in mc)
   {
      var c = mc[k];
      if(typeof c == "movieclip" && c._parent == mc && c._name == k)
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
         if(typeof s != "movieclip" || s._parent != mc || s._name != n)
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
   if(!mc._visible || mc.hitTestDisable == true || !mc.hitTest(x, y, true))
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
      // `mc`'s own shapes (the root's never count): Flash's hitTest counts every child's shapes, a hidden one's and one under a hidden or
      // hitTestDisable clip deeper down included (the popup layer's empty tutorial box, whose hidden text is two levels
      // under it, covered the start menu's lower buttons; the store's sort picker's hidden overlay took every click, #148).
      // The children, already answered above, are moved away while `mc` is tested, then put back.
      var moved = new Array();
      for(var j = 0; j < kids.length; j++)
      {
         var h = kids[j].c;
         if(h.hitTest(x, y, true))
         {
            moved.push(h);
            h._x += 1000000;
         }
      }
      hit = mc.hitTest(x, y, true);
      for(var m = 0; m < moved.length; m++)
      {
         moved[m]._x -= 1000000;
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

// The engine sends a listener a button (0 left, 1 right, 2 middle; +4 for a double click); Ruffle sends the left button
// to listeners with none. So listeners are kept behind a wrapper that passes on what has a button and the engine's
// events are sent from the host (daoMouse), for every button.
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
      this.target.onMouseMove();
   };
   w.onMouseWheel = function(delta, target)
   {
      this.target.onMouseWheel(delta, target);
   };
   // Ruffle's own down and up carry no button: not the engine's events.
   w.onMouseDown = function(button, target)
   {
      if(button != undefined)
      {
         this.target.onMouseDown(button, target);
      }
   };
   w.onMouseUp = function(button, target)
   {
      if(button != undefined)
      {
         this.target.onMouseUp(button, target);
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
// kind: "onMouseDown" or "onMouseUp"; button as above.
flash.external.ExternalInterface.addCallback("daoMouse", null, function(kind, button)
{
   if(_global.daoTrace == true)
   {
      trace("mouse " + kind + " " + button + " on " + Mouse.getTopMostEntity(false)._target + " (any shape: " + Mouse.getTopMostEntity(true)._target + ")");
   }
   var ls = _global.daoListeners.slice();
   for(var i = 0; i < ls.length; i++)
   {
      ls[i][kind](button, undefined);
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
   for(var n = 0; n < 2 && t != null && t != _root; n++)
   {
      if(_global.daoHandles(t))
      {
         return true;
      }
      var held = _global.daoChildren(t);
      for(var k = 0; k < held.length; k++)
      {
         if(_global.daoHandles(held[k]))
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

// A goto to frame 0 or below is the clip's first frame, as the game's player takes it, where Flash Player and Ruffle do nothing:
// the movies ask for frame 0 to start a clip again (a damage number's Hit clip, FloatyMessage.as DisplayHitMessage, played from
// the pool with GotoAndPlayForward(0); the portraits' level-up mark, the journal's stars). Seen in the running game (#356):
// floatylayer's PauseBorder_mc at frame 5, gotoAndStop(0) reads frame 1 and gotoAndPlay(0) plays on from 1.
var nativeGotoAndStop = MovieClip.prototype.gotoAndStop;
MovieClip.prototype.gotoAndStop = function(frame)
{
   if(typeof frame == "number" && frame < 1)
   {
      frame = 1;
   }
   return nativeGotoAndStop.call(this, frame);
};
var nativeGotoAndPlay = MovieClip.prototype.gotoAndPlay;
MovieClip.prototype.gotoAndPlay = function(frame)
{
   if(typeof frame == "number" && frame < 1)
   {
      frame = 1;
   }
   return nativeGotoAndPlay.call(this, frame);
};
// A picture of a file on disk (a save's screenshot) is named `img://FILE:<path>?...`, which is no URL Ruffle can read (the colon
// after the host). The same name, percent-escaped into a path: `img://file/<escaped>`, which the host reads as it does the engine's.
var nativeLoadMovie = MovieClip.prototype.loadMovie;
MovieClip.prototype.loadMovie = function(url, method)
{
   if(typeof url == "string" && url.substr(0, 11) == "img://FILE:")
   {
      url = "img://file/" + escape(url.substr(11));
   }
   return nativeLoadMovie.call(this, url, method);
};
var nativeLoadClip = MovieClipLoader.prototype.loadClip;
MovieClipLoader.prototype.loadClip = function(url, target)
{
   if(typeof url == "string" && url.substr(0, 11) == "img://FILE:")
   {
      url = "img://file/" + escape(url.substr(11));
   }
   return nativeLoadClip.call(this, url, target);
};
}
