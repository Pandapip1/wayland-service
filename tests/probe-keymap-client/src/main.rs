use anyhow::{Context as _, Result};
use wayland_client::{
	Connection, Dispatch, QueueHandle, delegate_noop,
	globals::{GlobalListContents, registry_queue_init},
	protocol::{
		wl_compositor::WlCompositor,
		wl_keyboard::WlKeyboard,
		wl_registry,
		wl_seat::WlSeat,
		wl_surface::WlSurface,
	},
};
use wayland_protocols::xdg::shell::client::{
	xdg_surface::{self, XdgSurface},
	xdg_toplevel::XdgToplevel,
	xdg_wm_base::{self, XdgWmBase},
};

struct State {
	configured: bool,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
	fn event(
		_: &mut Self,
		_: &wl_registry::WlRegistry,
		_: wl_registry::Event,
		_: &GlobalListContents,
		_: &Connection,
		_: &QueueHandle<Self>,
	) {
	}
}

impl Dispatch<XdgWmBase, ()> for State {
	fn event(
		_: &mut Self,
		wm_base: &XdgWmBase,
		event: xdg_wm_base::Event,
		_: &(),
		_: &Connection,
		_: &QueueHandle<Self>,
	) {
		if let xdg_wm_base::Event::Ping { serial } = event {
			wm_base.pong(serial);
		}
	}
}

impl Dispatch<XdgSurface, ()> for State {
	fn event(
		state: &mut Self,
		surface: &XdgSurface,
		event: xdg_surface::Event,
		_: &(),
		_: &Connection,
		_: &QueueHandle<Self>,
	) {
		if let xdg_surface::Event::Configure { serial } = event {
			surface.ack_configure(serial);
			state.configured = true;
			println!("{{\"event\":\"keymap-configure\"}}");
		}
	}
}

delegate_noop!(State: ignore WlCompositor);
delegate_noop!(State: ignore WlKeyboard);
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore XdgToplevel);

fn main() -> Result<()> {
	let connection = Connection::connect_to_env().context("connect to Wayland display")?;
	let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
	let qh = queue.handle();
	let compositor = globals.bind::<WlCompositor, _, _>(&qh, 4..=4, ())?;
	let seat = globals.bind::<WlSeat, _, _>(&qh, 1..=9, ())?;
	let _keyboard = seat.get_keyboard(&qh, ());
	let wm_base = globals.bind::<XdgWmBase, _, _>(&qh, 1..=1, ())?;
	let surface = compositor.create_surface(&qh, ());
	let xdg_surface = wm_base.get_xdg_surface(&surface, &qh, ());
	let toplevel = xdg_surface.get_toplevel(&qh, ());
	toplevel.set_app_id("wayland-service-keymap-probe".into());
	toplevel.set_title("Wayland service keymap regression probe".into());
	surface.commit();

	let mut state = State { configured: false };
	while !state.configured {
		queue.blocking_dispatch(&mut state)?;
	}
	println!("{{\"event\":\"keymap-probe-ready\"}}");
	loop {
		queue.blocking_dispatch(&mut state)?;
	}
}
