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
      flatlandShell = pkgs.writeShellScript "flatland-panel-shell" ''
        exec ${flatland}/bin/flatland --derez-with-item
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
        serviceConfig.ExecStart = "${service}/bin/stardust-xr-wayland-service --default-panel-shell-path ${flatlandShell} wayland-stardust";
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
        serviceConfig.ExecStart = "${pkgs.stardust-xr-gravity}/bin/gravity 0 0 -0.5 ${pkgs.wayland-colorbar}/bin/wayland-colorbar";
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
      ${builtins.readFile ./colourbar.py}

      from datetime import timedelta
      from pathlib import Path

      start_all()
      machine.succeed("loginctl enable-linger alice")
      machine.wait_for_x()
      machine.wait_for_unit("stardust-xr-server.service", "alice", timeout=timedelta(minutes=1))
      machine.wait_for_unit("stardust-xr-wayland-service.service", "alice", timeout=timedelta(minutes=1))
      machine.wait_until_succeeds("test -S /run/user/${uid}/wayland-stardust", timeout=timedelta(minutes=1))
      machine.succeed("systemctl --user -M alice@.host start wayland-regression-client.service")

      with subtest("a client that never binds wl_seat maps through the real panel shell"):
          def mapped(_: bool) -> bool:
              machine.screenshot("seatless-toplevel")
              return colorbar_visible(Path(machine.out_dir) / "seatless-toplevel.png")

          retry(mapped, timeout=timedelta(minutes=1))

      with subtest("the service stays alive and runs the Vulkan validation layer"):
          machine.succeed("systemctl --user -M alice@.host is-active stardust-xr-wayland-service.service")
          pid = machine.succeed("systemctl --user -M alice@.host show -p MainPID --value stardust-xr-wayland-service.service").strip()
          mappings = machine.succeed(f"cat /proc/{pid}/maps")
          assert "libVkLayer_khronos_validation.so" in mappings
          journal = machine.succeed("journalctl --no-pager -o cat _UID=${uid} _SYSTEMD_USER_UNIT=stardust-xr-wayland-service.service")
          assert "VUID-" not in journal
          machine.succeed("journalctl --no-pager -o cat _UID=${uid} _SYSTEMD_USER_UNIT=stardust-xr-wayland-service.service > /tmp/wayland-service-journal.txt")
          machine.copy_from_vm("/tmp/wayland-service-journal.txt")
    '';
}
