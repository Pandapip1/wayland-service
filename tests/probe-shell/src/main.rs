use std::{future::pending, sync::atomic::{AtomicUsize, Ordering}};

use anyhow::{Context as _, Result, bail};
use gluon_ipc::{Handler, RefExt as _};
use stardust_xr_fusion::{
	client::{Client, DefaultHandler},
	dmatex::{DmatexRef, DmatexSubmitRelease},
	keymap::{Keymap, KeymapHandler},
	spatial::SpatialRef,
	types::Size2,
};
use stardust_xr_panels::{
	panel_item::{
		ChildState, Geometry, ModifierState, PanelItem, PanelShell, PanelShellHandler, SurfaceId,
		SurfaceUpdateTarget,
	},
	panel_item_acceptor::{PanelItemAcceptor, PanelItemAcceptorHandler},
	protected_panel_provider::get_env_var_panel,
};

#[derive(Handler)]
struct ProbeShell {
	updates: AtomicUsize,
}

#[derive(Handler)]
struct UnregisteredKeymap;

impl KeymapHandler for UnregisteredKeymap {}

impl PanelShellHandler for ProbeShell {
	async fn update_surface_dmatex(
		&self,
		_ctx: gluon_ipc::Context,
		surface: SurfaceUpdateTarget,
		_dmatex: DmatexRef,
		_acquire_point: u64,
		_release_point: DmatexSubmitRelease,
		_opaque: bool,
		_src: Option<stardust_xr_panels::panel_item::Rect>,
	) {
		let number = self.updates.fetch_add(1, Ordering::Relaxed) + 1;
		println!("{{\"event\":\"panel-update\",\"number\":{number},\"surface\":\"{surface:?}\"}}");
	}

	async fn toplevel_resized(&self, _ctx: gluon_ipc::Context, _new_size: Size2) {}
	async fn toplevel_max_size(&self, _ctx: gluon_ipc::Context, _max_size: Option<Size2>) {}
	async fn toplevel_min_size(&self, _ctx: gluon_ipc::Context, _min_size: Option<Size2>) {}
	async fn toplevel_fullscreen(&self, _ctx: gluon_ipc::Context, _fullscreen_active: bool) {}
	async fn toplevel_title(&self, _ctx: gluon_ipc::Context, _title: String) {}
	async fn toplevel_app_id(&self, _ctx: gluon_ipc::Context, _app_id: String) {}
	async fn set_cursor_visuals(&self, _ctx: gluon_ipc::Context, _geometry: Option<Geometry>) {}
	async fn create_child(&self, _ctx: gluon_ipc::Context, _child: ChildState) {}
	async fn move_child(&self, _ctx: gluon_ipc::Context, _child_id: u64, _geometry: Geometry) {}
	async fn destroy_child(&self, _ctx: gluon_ipc::Context, _child_id: u64) {}
}

#[derive(Handler)]
struct ProbeAcceptor {
	shell: PanelShell,
	output_spatial: SpatialRef,
	keymap: Keymap,
}

impl PanelItemAcceptorHandler for ProbeAcceptor {
	async fn accept(
		&self,
		_ctx: gluon_ipc::Context,
		item: PanelItem,
	) -> (PanelShell, SpatialRef) {
		println!("{{\"event\":\"panel-accepted\"}}");
		item
			.key(
				SurfaceId::Toplevel,
				30_u32,
				true,
				ModifierState {
					depressed: 0,
					latched: 0,
					locked: 0,
					layout_group: 0,
				},
				self.keymap.clone(),
				None,
			)
			.expect("send unresolved public keymap event to panel item");
		println!("{{\"event\":\"unregistered-keymap-sent\"}}");
		(self.shell.clone(), self.output_spatial.clone())
	}
}

#[tokio::main]
async fn main() -> Result<()> {
	let (_client, root) = Client::<DefaultHandler>::connect(&[])
		.await
		.context("connect probe shell to Stardust server")?;
	let (shell_node, shell_ref) = ProbeShell {
		updates: AtomicUsize::new(0),
	}
	.to_node()
	.context("create probe panel shell")?;
	let shell: PanelShell = shell_ref.into();
	let (keymap_node, keymap_ref) = UnregisteredKeymap
		.to_node()
		.context("create unregistered public keymap")?;
	let keymap: Keymap = keymap_ref.into();
	let (acceptor_node, acceptor_ref) = ProbeAcceptor {
		shell,
		output_spatial: root,
		keymap,
	}
	.to_node()
	.context("create probe panel acceptor")?;
	let acceptor: PanelItemAcceptor = acceptor_ref.into();
	if !get_env_var_panel(acceptor).await {
		bail!("protected panel provider rejected the probe acceptor");
	}
	println!("{{\"event\":\"panel-provider-success\"}}");
	let _nodes = (shell_node, keymap_node, acceptor_node);
	pending::<()>().await;
	Ok(())
}
