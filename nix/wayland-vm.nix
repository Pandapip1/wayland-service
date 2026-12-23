{
  pkgs,
  service,
  server,
  flatland,
}:
{
  name = "stardust-xr-wayland-service-0.53-vm";
  timeout = 300;

  nodes.machine =
    { config, lib, ... }:
    let
      probeShell = pkgs.writeShellScript "wayland-service-probe-shell" ''
        exec ${service}/bin/wayland-service-probe-shell
      '';
      notifyReady = pkgs.writeShellScript "notify-ready" ''
        systemd-notify --ready
      '';
    in
    {
      imports = [ "${pkgs.path}/nixos/tests/common/openxr.nix" ];

      services.monado.enable = lib.mkForce false;
      virtualisation.memorySize = 4096;
      virtualisation.qemu.options = [
        "-vga none"
        "-device virtio-gpu-pci"
      ];
      environment.variables = {
        LIBGL_ALWAYS_SOFTWARE = "1";
        MESA_LOADER_DRIVER_OVERRIDE = "llvmpipe";
        VK_DRIVER_FILES = "${pkgs.mesa.drivers}/share/vulkan/icd.d/lvp_icd.x86_64.json";
      };

      users.users.alice.extraGroups = [ "render" ];
      services.udev.extraRules = ''
        SUBSYSTEM=="misc", KERNEL=="udmabuf", GROUP="render", MODE="0660"
      '';

      systemd.user.services.stardust-xr-server = {
        wantedBy = [ "xdg-desktop-autostart.target" ];
        serviceConfig = {
          Type = "notify";
          NotifyAccess = "all";
          ExecStart = "${server}/bin/stardust-xr-server --force-flatscreen -e ${notifyReady}";
        };
        environment = {
          RUST_BACKTRACE = "full";
          VK_LAYER_PATH = "${pkgs.vulkan-validation-layers}/share/vulkan/explicit_layer.d";
          VK_INSTANCE_LAYERS = "VK_LAYER_KHRONOS_validation";
          inherit (config.environment.variables)
            LIBGL_ALWAYS_SOFTWARE
            MESA_LOADER_DRIVER_OVERRIDE
            VK_DRIVER_FILES
            ;
        };
      };

      systemd.user.services.stardust-xr-wayland-service = {
        wantedBy = [ "xdg-desktop-autostart.target" ];
        requires = [ "stardust-xr-server.service" ];
        after = [ "stardust-xr-server.service" ];
        serviceConfig.ExecStart = "${service}/bin/stardust-xr-wayland-service --default-panel-shell-path ${probeShell} wayland-stardust";
        environment = {
          RUST_BACKTRACE = "full";
          inherit (config.systemd.user.services.stardust-xr-server.environment)
            VK_LAYER_PATH
            VK_INSTANCE_LAYERS
            LIBGL_ALWAYS_SOFTWARE
            MESA_LOADER_DRIVER_OVERRIDE
            VK_DRIVER_FILES
            ;
        };
      };

      systemd.user.services.wayland-regression-client = {
        requires = [ "stardust-xr-wayland-service.service" ];
        after = [ "stardust-xr-wayland-service.service" ];
        serviceConfig.ExecStart = "${service}/bin/wayland-service-probe-client";
        environment = {
          DISPLAY = "";
          WAYLAND_DISPLAY = "wayland-stardust";
        };
      };

      systemd.user.services.wayland-keymap-regression-client = {
        requires = [ "stardust-xr-wayland-service.service" ];
        after = [ "stardust-xr-wayland-service.service" ];
        serviceConfig.ExecStart = "${service}/bin/wayland-service-probe-keymap-client";
        environment = {
          DISPLAY = "";
          WAYLAND_DISPLAY = "wayland-stardust";
        };
      };
    };

  extraPythonPackages = p: [ p.pillow ];

  testScript =
    { nodes, ... }:
    let
      uid = toString nodes.machine.users.users.alice.uid;
    in
    ''
      from datetime import timedelta
      import json

      start_all()
      machine.succeed("loginctl enable-linger alice")
      machine.wait_for_x()
      machine.wait_for_unit("stardust-xr-server.service", "alice", timeout=timedelta(minutes=1))
      machine.wait_for_unit("stardust-xr-wayland-service.service", "alice", timeout=timedelta(minutes=1))
      machine.wait_until_succeeds("test -S /run/user/${uid}/wayland-stardust", timeout=timedelta(minutes=1))
      machine.succeed("systemctl --user -M alice@.host start wayland-regression-client.service")

      def journal(unit: str) -> str:
          return machine.succeed(f"journalctl --no-pager -o cat _UID=${uid} _SYSTEMD_USER_UNIT={unit}")

      def probe_events(unit: str) -> list[dict]:
          return [json.loads(line) for line in journal(unit).splitlines() if line.startswith("{")]

      with subtest("a client that never binds wl_seat reaches a real protected panel shell"):
          def panel_ready(_: bool) -> bool:
              return any(event["event"] == "panel-provider-success" for event in probe_events("stardust-xr-wayland-service.service"))

          retry(panel_ready, timeout=timedelta(minutes=1))
          machine.screenshot("seatless-panel-probe")

      with subtest("the panel shell receives every SHM producer frame"):
          def frames_delivered(_: bool) -> bool:
              client = probe_events("wayland-regression-client.service")
              completed = [event for event in client if event["event"] == "complete"]
              shell = probe_events("stardust-xr-wayland-service.service")
              updates = [event for event in shell if event["event"] == "panel-update"]
              return len(completed) == 1 and len(updates) == completed[0]["frames"]

          retry(frames_delivered, timeout=timedelta(minutes=1))

      with subtest("an unresolved public keymap reports a store lookup failure"):
          machine.succeed("systemctl --user -M alice@.host start wayland-keymap-regression-client.service")

          def keymap_probe_ready(_: bool) -> bool:
              return any(event["event"] == "keymap-probe-ready" for event in probe_events("wayland-keymap-regression-client.service"))

          retry(keymap_probe_ready, timeout=timedelta(minutes=1))

          def unresolved_keymap_sent(_: bool) -> bool:
              return any(event["event"] == "unregistered-keymap-sent" for event in probe_events("stardust-xr-wayland-service.service"))

          retry(unresolved_keymap_sent, timeout=timedelta(minutes=1))

          def keymap_lookup_reported(_: bool) -> bool:
              return "keymap store does not know keyboard keymap" in journal("stardust-xr-wayland-service.service")

          retry(keymap_lookup_reported, timeout=timedelta(minutes=1))

      with subtest("the service stays alive and runs the Vulkan validation layer"):
          machine.succeed("systemctl --user -M alice@.host is-active stardust-xr-wayland-service.service")
          pid = machine.succeed("systemctl --user -M alice@.host show -p MainPID --value stardust-xr-wayland-service.service").strip()
          mappings = machine.succeed(f"cat /proc/{pid}/maps")
          assert "libVkLayer_khronos_validation.so" in mappings
          service_journal = journal("stardust-xr-wayland-service.service")
          assert "VUID-" not in service_journal
          machine.succeed("journalctl --no-pager -o cat _UID=${uid} > /tmp/wayland-service-journal.txt")
          machine.copy_from_vm("/tmp/wayland-service-journal.txt")
    '';
}
