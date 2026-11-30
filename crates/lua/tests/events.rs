mod common;

use common::*;
use gband_core::action::Action;
use gband_core::input::{Modifiers, MouseButton, WheelDirection};
use gband_core::layout::{BandId, WindowId};
use gband_core::view::ViewAction;
use gband_lua::{Binding, BoxCell, CallbackId, Config, Dispatch, Event, Pointer, PointerTarget};

fn focus(window: u32, previous: u32) -> Event {
    Event::FocusChanged {
        window: Some(WindowId(window)),
        previous: Some(WindowId(previous)),
    }
}

fn log(config: &Config) -> Vec<String> {
    global(config, "log")
}

#[test]
fn handler_receives_the_payload() {
    let scratch = Scratch::new("payload");
    scratch.write(
        "log = {}\ngband.on('TerminalResized', function(e) log[#log + 1] = e.cols .. 'x' .. e.rows end)",
    );
    let config = scratch.loaded();
    clean(&config.runtime.emit(&Event::TerminalResized {
        cols: 100,
        rows: 30,
    }));
    assert_eq!(log(&config), ["100x30"]);
}

#[test]
fn every_built_in_payload() {
    let scratch = Scratch::new("payloads");
    scratch.write(
        "log = {}
local function record(e)
  local keys = {}
  for k, v in pairs(e) do keys[#keys + 1] = k .. '=' .. tostring(v) end
  table.sort(keys)
  log[#log + 1] = table.concat(keys, ',')
end
for _, name in ipairs({ 'Attached', 'FocusChanged', 'BandChanged', 'WindowOpened', 'WindowClosed', 'ConfigReloaded', 'KeyTableChanged' }) do
  gband.on(name, record)
end",
    );
    let config = scratch.loaded();
    for event in [
        Event::Attached {
            session: "main".to_owned(),
        },
        Event::FocusChanged {
            window: None,
            previous: Some(WindowId(2)),
        },
        Event::BandChanged {
            band: BandId(2),
            previous: BandId(1),
        },
        Event::WindowOpened {
            window: WindowId(3),
            band: BandId(1),
        },
        Event::WindowClosed {
            window: WindowId(3),
            band: BandId(1),
        },
        Event::ConfigReloaded,
        Event::KeyTableChanged {
            table: "prefix".to_owned(),
            previous: "root".to_owned(),
        },
    ] {
        clean(&config.runtime.emit(&event));
    }
    assert_eq!(
        log(&config),
        [
            "session=main",
            "previous=2",
            "band=2,previous=1",
            "band=1,window=3",
            "band=1,window=3",
            "",
            "previous=root,table=prefix",
        ]
    );
}

#[test]
fn once() {
    let scratch = Scratch::new("once");
    scratch.write("log = {}\ngband.on('FocusChanged', function(e) log[#log + 1] = 'ran' end, { once = true })");
    let config = scratch.loaded();
    clean(&config.runtime.emit(&focus(1, 2)));
    clean(&config.runtime.emit(&focus(2, 1)));
    assert_eq!(log(&config), ["ran"]);
}

#[test]
fn payload_copies_are_separate() {
    let scratch = Scratch::new("copies");
    scratch.write(
        "log = {}
gband.on('FocusChanged', function(e) e.window = nil end)
gband.on('FocusChanged', function(e) log[#log + 1] = tostring(e.window) end)",
    );
    let config = scratch.loaded();
    clean(&config.runtime.emit(&focus(1, 2)));
    assert_eq!(log(&config), ["1"]);
}

#[test]
fn handlers_run_in_registration_order() {
    let scratch = Scratch::new("order");
    scratch.write(
        "log = {}
gband.on('FocusChanged', function() log[#log + 1] = 'a' end)
gband.on('FocusChanged', function() log[#log + 1] = 'b' end)
gband.on('FocusChanged', function() log[#log + 1] = 'c' end)",
    );
    let config = scratch.loaded();
    clean(&config.runtime.emit(&focus(1, 2)));
    assert_eq!(log(&config), ["a", "b", "c"]);
}

#[test]
fn unknown_event() {
    let scratch = Scratch::new("unknown");
    let path = scratch.write("\ngband.on('FocusChange', function() end)");
    let error = scratch.load().err().unwrap();
    assert_error_at(&error, &path, 2, "FocusChange");
}

#[test]
fn invalid_handlers() {
    for (index, call) in [
        "gband.on('FocusChanged', 'not a function')",
        "gband.on('FocusChanged', function() end, { pattern = 'x' })",
        "gband.on('FocusChanged', function() end, { group = 'absent' })",
        "gband.on('FocusChanged', function() end, { group = 42 })",
        "gband.on('FocusChanged', function() end, { once = 'yes' })",
        "gband.on(5, function() end)",
        "gband.augroup('')",
        "gband.augroup('g', { clear = 'no' })",
    ]
    .into_iter()
    .enumerate()
    {
        let scratch = Scratch::new(&format!("invalid-{index}"));
        let path = scratch.write(&format!("\n\n{call}"));
        let error = scratch
            .load()
            .err()
            .unwrap_or_else(|| panic!("{call} loaded"));
        assert_error_at(&error, &path, 3, "");
    }
}

#[test]
fn clear_on_redefinition() {
    let scratch = Scratch::new("clear");
    scratch.write(
        "log = {}
first = gband.augroup('g')
gband.on('FocusChanged', function() log[#log + 1] = 'first' end, { group = first })
second = gband.augroup('g')
gband.on('FocusChanged', function() log[#log + 1] = 'second' end, { group = second })",
    );
    let config = scratch.loaded();
    clean(&config.runtime.emit(&focus(1, 2)));
    assert_eq!(log(&config), ["second"]);
    assert_eq!(
        global::<i64>(&config, "first"),
        global::<i64>(&config, "second")
    );
}

#[test]
fn keep_without_clear() {
    let scratch = Scratch::new("keep");
    scratch.write(
        "log = {}
gband.augroup('g')
gband.on('FocusChanged', function() log[#log + 1] = 'first' end, { group = 'g' })
gband.augroup('g', { clear = false })
gband.on('FocusChanged', function() log[#log + 1] = 'second' end, { group = 'g' })",
    );
    let config = scratch.loaded();
    clean(&config.runtime.emit(&focus(1, 2)));
    assert_eq!(log(&config), ["first", "second"]);
}

#[test]
fn group_by_name() {
    let scratch = Scratch::new("group-name");
    scratch.write(
        "log = {}
gband.augroup('other')
id = gband.augroup('g')
gband.on('FocusChanged', function() log[#log + 1] = 'named' end, { group = 'g' })
gband.augroup(id == gband.augroup('g', { clear = false }) and 'g' or 'mismatch')",
    );
    let config = scratch.loaded();
    clean(&config.runtime.emit(&focus(1, 2)));
    assert!(log(&config).is_empty());
}

#[test]
fn pattern_match() {
    let scratch = Scratch::new("pattern");
    scratch.write(
        "log = {}
gband.on('User', function(e) log[#log + 1] = 'first ' .. e.name .. ' ' .. e.data.n end, { pattern = 'hello.ready' })
gband.on('User', function(e) log[#log + 1] = 'second' end, { pattern = 'other' })
gband.on('User', function(e) log[#log + 1] = 'any ' .. e.name end)
gband.bind('alt+e', function()
  gband.emit('hello.ready', { n = 1 })
  log[#log + 1] = 'after'
end)",
    );
    let config = scratch.loaded();
    let Binding::Callback(callback) = config.keymap["root"][0].1 else {
        panic!("not a function");
    };
    clean(&config.runtime.call(callback));
    assert_eq!(
        log(&config),
        ["first hello.ready 1", "any hello.ready", "after"]
    );
}

#[test]
fn emit_outside_a_callback_fails() {
    let scratch = Scratch::new("emit-loading");
    let path = scratch.write("\ngband.emit('x')");
    let error = scratch.load().err().unwrap();
    assert_error_at(&error, &path, 2, "callback");
}

#[test]
fn spawn_from_an_event_handler() {
    let scratch = Scratch::new("spawn");
    scratch.write(
        "gband.on('User', function() gband.spawn({ cmd = 'fish' }) end, { pattern = 'go' })
gband.bind('alt+e', function() gband.emit('go') end)",
    );
    let config = scratch.loaded();
    let Binding::Callback(callback) = config.keymap["root"][0].1 else {
        panic!("not a function");
    };
    let outcome = config.runtime.call(callback);
    clean(&outcome);
    assert_eq!(
        outcome.dispatched,
        [Dispatch::Spawn(
            Some(gband_core::layout::Program::CommandLine("fish".to_owned())).into()
        )]
    );
}

#[test]
fn handler_dispatches_are_returned() {
    let scratch = Scratch::new("dispatch");
    scratch.write("gband.on('WindowOpened', function() gband.action.focus_column_left() end)");
    let config = scratch.loaded();
    let outcome = config.runtime.emit(&Event::WindowOpened {
        window: WindowId(2),
        band: BandId(1),
    });
    clean(&outcome);
    assert_eq!(
        outcome.dispatched,
        [Dispatch::Action(Action::View(ViewAction::FocusLeft))]
    );
}

#[test]
fn error_in_a_callback() {
    let scratch = Scratch::new("handler-error");
    let file = scratch.client_plugin("first",
        "log = {}\ngband.on('FocusChanged', function()\n  log[#log + 1] = 'first'\n  error('handler failed')\nend)",
    );
    scratch.client_plugin(
        "second",
        "gband.on('FocusChanged', function() log[#log + 1] = 'second' end)",
    );
    let config = scratch.loaded();
    let outcome = config.runtime.emit(&focus(1, 2));
    assert_eq!(outcome.errors.len(), 1, "{:?}", outcome.errors);
    assert_eq!(outcome.errors[0].plugin.as_deref(), Some("first"));
    assert_error_at(&outcome.errors[0], &file, 4, "handler failed");
    let again = config.runtime.emit(&focus(2, 1));
    assert_eq!(again.errors.len(), 1);
    assert_eq!(log(&config), ["first", "second", "first", "second"]);
}

const RECORD: &str = "log = {}
function record(e)
  local keys = {}
  for k, v in pairs(e) do keys[#keys + 1] = k .. '=' .. tostring(v) end
  table.sort(keys)
  log[#log + 1] = table.concat(keys, ',')
end
";

fn pointer(target: PointerTarget) -> Pointer {
    Pointer {
        col: 45,
        row: 3,
        modifiers: Modifiers::CTRL,
        target,
        window: Some(WindowId(1)),
        plugin_window: None,
        content: Some((4, 2)),
        boxed: Some(BoxCell {
            col: 5,
            row: 3,
            width: 40,
            height: 24,
        }),
        table: "root".to_owned(),
    }
}

#[test]
fn mouse_event_payloads() {
    let scratch = Scratch::new("mouse-payloads");
    scratch.write(&format!(
        "{RECORD}for _, name in ipairs({{ 'MousePressed', 'MouseReleased', 'MouseDragged', 'MouseScrolled' }}) do gband.on(name, record) end"
    ));
    let config = scratch.loaded();
    let ribbon = Pointer {
        window: None,
        content: None,
        boxed: None,
        modifiers: Modifiers::NONE,
        ..pointer(PointerTarget::Ribbon)
    };
    for event in [
        Event::MousePressed {
            button: MouseButton::Left,
            pointer: pointer(PointerTarget::Window),
        },
        Event::MouseReleased {
            button: MouseButton::Right,
            pointer: pointer(PointerTarget::Window),
        },
        Event::MouseDragged {
            button: MouseButton::Middle,
            pointer: Pointer {
                plugin_window: Some(7),
                ..pointer(PointerTarget::PluginWindow)
            },
        },
        Event::MouseScrolled {
            direction: WheelDirection::Up,
            pointer: ribbon,
        },
    ] {
        clean(&config.runtime.emit(&event));
    }
    let boxed = "box_col=5,box_height=24,box_row=3,box_width=40";
    let cells = "col=45,content_col=4,content_row=2,ctrl=true";
    assert_eq!(
        log(&config),
        [
            format!(
                "alt=false,{boxed},button=left,{cells},row=3,shift=false,table=root,target=window,window=1"
            ),
            format!(
                "alt=false,{boxed},button=right,{cells},row=3,shift=false,table=root,target=window,window=1"
            ),
            format!(
                "alt=false,{boxed},button=middle,{cells},plugin_window=7,row=3,shift=false,table=root,target=plugin_window,window=1"
            ),
            "alt=false,col=45,ctrl=false,direction=up,row=3,shift=false,table=root,target=ribbon"
                .to_owned(),
        ]
    );
}

#[test]
fn mouse_binding_function_receives_the_payload() {
    let scratch = Scratch::new("mouse-binding");
    scratch.write(&format!(
        "{RECORD}gband.keymap.set('prefix', 'leftmouse', record)"
    ));
    let config = scratch.loaded();
    let Some(Binding::Callback(callback)) =
        config.keymap["prefix"].first().map(|(_, binding)| *binding)
    else {
        panic!("{:?}", config.keymap);
    };
    let at = Pointer {
        col: 12,
        row: 3,
        table: "prefix".to_owned(),
        ..pointer(PointerTarget::Window)
    };
    clean(
        &config
            .runtime
            .call_pressed(callback, MouseButton::Left, &at),
    );
    assert_eq!(
        log(&config),
        [
            "alt=false,box_col=5,box_height=24,box_row=3,box_width=40,button=left,col=12,content_col=4,content_row=2,ctrl=true,row=3,shift=false,table=prefix,target=window,window=1"
        ]
    );
}

fn mouse_callback(config: &Config, table: &str) -> CallbackId {
    match config.keymap[table].first().map(|(_, binding)| *binding) {
        Some(Binding::Callback(callback)) => callback,
        other => panic!("{table} is bound to {other:?}"),
    }
}

#[test]
fn only_false_declines() {
    let scratch = Scratch::new("declines");
    scratch.plugin_file(
        "broken",
        "lua/broken/init.lua",
        "return { setup = function()
  gband.keymap.set('broken', 'leftmouse', function() return false end)
  error('setup failed')
end }",
    );
    scratch.write(
        "gband.plugin('broken')
gband.action.register('pass', function() return false end)
gband.keymap.set('action', 'leftmouse', gband.action.pass)
for name, body in pairs({
  bare = 'return false',
  pair = 'return false, 1',
  nothing = 'return',
  explicit_nil = 'return nil',
  zero = 'return 0',
  word = 'return \"false\"',
  raises = 'error(\"no\")',
}) do
  gband.keymap.set(name, 'leftmouse', load(body))
end",
    );
    let config = scratch.loaded();
    let at = pointer(PointerTarget::Window);
    for (table, declined) in [
        ("bare", true),
        ("pair", true),
        ("action", true),
        ("nothing", false),
        ("explicit_nil", false),
        ("zero", false),
        ("word", false),
        ("raises", false),
        ("broken", false),
    ] {
        let callback = mouse_callback(&config, table);
        let pressed = config
            .runtime
            .call_pressed(callback, MouseButton::Left, &at);
        assert_eq!(pressed.declined, declined, "{table} pressed");
        let scrolled = config
            .runtime
            .call_scrolled(callback, WheelDirection::Down, &at);
        assert_eq!(scrolled.declined, declined, "{table} scrolled");
        assert!(!config.runtime.call(callback).declined, "{table} called");
    }
    let broken = mouse_callback(&config, "broken");
    assert!(
        config
            .runtime
            .call_pressed(broken, MouseButton::Left, &at)
            .disabled
    );
}
