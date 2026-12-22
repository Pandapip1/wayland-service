{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    crane.url = "github:ipetkov/crane";
    server.url = "github:StardustXR/server/8cfe13ed5a17bb75cd6290516681532530d965eb";
    flatland.url = "github:StardustXR/flatland/1c3c7bd8f4094ebc27d2287acfe02e04c27484dd";

    server.inputs.nixpkgs.follows = "nixpkgs";
    flatland.inputs.nixpkgs.follows = "nixpkgs";
    flatland.inputs.crane.follows = "crane";
  };

  outputs =
    {
      self,
      nixpkgs,
      crane,
      server,
      flatland,
    }:
    let
      supportedSystems = [
        "aarch64-linux"
        "x86_64-linux"
      ];
      forAllSystems = nixpkgs.lib.genAttrs supportedSystems;
      nixpkgsFor = forAllSystems (system: import nixpkgs { inherit system; });
    in
    {
      packages = forAllSystems (
        system:
        let
          pkgs = nixpkgsFor.${system};
          craneLib = crane.mkLib pkgs;
        in
        {
          default = craneLib.buildPackage {
            src = ./.;
            cargoLock = ./Cargo.lock;
            # also build display-socket-finder
            cargoExtraArgs = "--locked --workspace";

            buildInputs = [ pkgs.libxcb ];

            # vulkano dlopens libvulkan (guarded since crane's deps-only build runs this too)
            postFixup = ''
              if [ -e $out/bin/stardust-xr-wayland-service ]; then
                patchelf $out/bin/stardust-xr-wayland-service --add-rpath ${pkgs.vulkan-loader}/lib
              fi
            '';

            STARDUST_RES_PREFIXES = pkgs.stdenvNoCC.mkDerivation {
              name = "data";
              src = ./.;

              buildPhase = "cp -r $src/data $out";
            };
          };
        }
      );

      checks = forAllSystems (system:
        nixpkgs.lib.optionalAttrs (system == "x86_64-linux") (
          let
            pkgs = nixpkgsFor.${system};
          in
          {
          wayland-vm = pkgs.testers.nixosTest (import ./nix/wayland-vm.nix {
            inherit pkgs;
            service = self.packages.${system}.default;
            server = server.packages.${system}.default;
            flatland = flatland.packages.${system}.default;
          });
          }
        )
      );

      devShells = forAllSystems (
        system:
        let
          pkgs = nixpkgsFor.${system};
        in
        {
          default = pkgs.mkShell {
            nativeBuildInputs = with pkgs; [
              cargo
              rustc
            ];
            buildInputs = [ pkgs.libxcb ];
          };
        }
      );
    };
}
