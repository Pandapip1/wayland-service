use std::{io::Write, os::fd::OwnedFd};

use anyhow::{Context as _, Result};
use memfd::MemfdOptions;
use wayland_client::{
	Connection, Dispatch, QueueHandle, delegate_noop,
	globals::{GlobalListContents, registry_queue_init},
	protocol::{
		wl_buffer::{self, WlBuffer},
		wl_compositor::WlCompositor,
		wl_keyboard::WlKeyboard,
		wl_registry,
		wl_seat::WlSeat,
		wl_shm::{Format, WlShm},
		wl_shm_pool::WlShmPool,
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
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore WlKeyboard);
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlShmPool);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore XdgToplevel);

fn buffer(shm: &WlShm, qh: &QueueHandle<State>) -> Result<WlBuffer> {
	let mut file = MemfdOptions::default()
		.create("wayland-service-keymap-probe")?
		.into_file();
	file.set_len(4)?;
	file.write_all(&0x0000ffff_u32.to_ne_bytes())?;
	file.flush()?;
	let fd: OwnedFd = file.into();
	let pool = shm.create_pool(fd, 4, qh, ());
	Ok(pool.create_buffer(0, 1, 1, 4, Format::Xrgb8888, qh, ()))
}

fn main() -> Result<()> {
	let connection = Connection::connect_to_env().context("connect to Wayland display")?;
	let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
	let qh = queue.handle();
	let compositor = globals.bind::<WlCompositor, _, _>(&qh, 4..=4, ())?;
	let seat = globals.bind::<WlSeat, _, _>(&qh, 1..=9, ())?;
	let _keyboard = seat.get_keyboard(&qh, ());
	let shm = globals.bind::<WlShm, _, _>(&qh, 1..=1, ())?;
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
	let buffer = buffer(&shm, &qh)?;
	surface.attach(Some(&buffer), 0, 0);
	surface.damage_buffer(0, 0, 1, 1);
	surface.commit();
	println!("{{\"event\":\"keymap-probe-ready\"}}");
	loop {
		queue.blocking_dispatch(&mut state)?;
	}
}
