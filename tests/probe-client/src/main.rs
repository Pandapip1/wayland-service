use std::{io::Write, os::fd::OwnedFd};

use anyhow::{Context as _, Result};
use memfd::MemfdOptions;
use wayland_client::{
	Connection, Dispatch, QueueHandle, delegate_noop,
	globals::{GlobalListContents, registry_queue_init},
	protocol::{
		wl_buffer::{self, WlBuffer},
		wl_callback::{self, WlCallback},
		wl_compositor::WlCompositor,
		wl_registry,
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

const FRAME_COUNT: usize = 32;
const WIDTH: i32 = 320;
const HEIGHT: i32 = 180;
const PIXEL_BYTES: i32 = 4;
const STRIDE: i32 = WIDTH * PIXEL_BYTES;
const BUFFER_BYTES: i32 = STRIDE * HEIGHT;

struct State {
	configured: bool,
	frame_done: bool,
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
			println!("{{\"event\":\"configure\"}}");
		}
	}
}

impl Dispatch<WlCallback, ()> for State {
	fn event(
		state: &mut Self,
		_: &WlCallback,
		event: wl_callback::Event,
		_: &(),
		_: &Connection,
		_: &QueueHandle<Self>,
	) {
		if let wl_callback::Event::Done { .. } = event {
			state.frame_done = true;
		}
	}
}

delegate_noop!(State: ignore WlCompositor);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlShmPool);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore XdgToplevel);

fn frame_pixels(frame: usize) -> Vec<u8> {
	let colours = [0x00ffff00_u32, 0x0000ffff, 0x0000ff00, 0x00ff00ff];
	let pixel = colours[frame % colours.len()].to_ne_bytes();
	pixel.repeat((WIDTH * HEIGHT) as usize)
}

fn buffer(shm: &WlShm, qh: &QueueHandle<State>, frame: usize) -> Result<WlBuffer> {
	let mut file = MemfdOptions::default()
		.create("wayland-service-probe-frame")?
		.into_file();
	file.set_len(BUFFER_BYTES.into())?;
	file.write_all(&frame_pixels(frame))?;
	file.flush()?;
	let fd: OwnedFd = file.into();
	let pool = shm.create_pool(fd, BUFFER_BYTES, qh, ());
	Ok(pool.create_buffer(0, WIDTH, HEIGHT, STRIDE, Format::Xrgb8888, qh, ()))
}

fn main() -> Result<()> {
	let connection = Connection::connect_to_env().context("connect to Wayland display")?;
	let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
	let qh = queue.handle();
	let compositor = globals.bind::<WlCompositor, _, _>(&qh, 4..=4, ())?;
	let shm = globals.bind::<WlShm, _, _>(&qh, 1..=1, ())?;
	let wm_base = globals.bind::<XdgWmBase, _, _>(&qh, 1..=1, ())?;
	let surface = compositor.create_surface(&qh, ());
	let xdg_surface = wm_base.get_xdg_surface(&surface, &qh, ());
	let toplevel = xdg_surface.get_toplevel(&qh, ());
	toplevel.set_app_id("wayland-service-regression-probe".into());
	toplevel.set_title("Wayland service regression probe".into());
	surface.commit();

	let mut state = State {
		configured: false,
		frame_done: false,
	};
	while !state.configured {
		queue.blocking_dispatch(&mut state)?;
	}
	for frame in 0..FRAME_COUNT {
		let buffer = buffer(&shm, &qh, frame)?;
		surface.attach(Some(&buffer), 0, 0);
		surface.damage_buffer(0, 0, WIDTH, HEIGHT);
		surface.frame(&qh, ());
		surface.commit();
		state.frame_done = false;
		while !state.frame_done {
			queue.blocking_dispatch(&mut state)?;
		}
		println!("{{\"event\":\"frame\",\"number\":{frame}}}");
	}
	println!("{{\"event\":\"complete\",\"frames\":{FRAME_COUNT}}}");
	Ok(())
}
