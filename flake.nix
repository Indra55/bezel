{
  description = "Bezel - trackpad edge gesture daemon";

  inputs = {
    nixpkgs.url = "github:yzhou216/nixpkgs?ref=bezel-init"; # TODO: wait for merge into Nixpkgs master
  };

  outputs =
    { self, nixpkgs }:
    let
      forAllSystems =
        callback:
        nixpkgs.lib.genAttrs [
          "x86_64-linux"
          "aarch64-linux"
        ] (system: callback nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: {
        # Build with `$ nix build .#default`
        default = pkgs.bezel.overrideAttrs (old: {
          pname = "bezel";
          version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package.version;
          src = ./.;
          cargoHash = "";
          cargoSha256 = "";
          cargoDeps = pkgs.rustPlatform.importCargoLock {
            lockFile = ./Cargo.lock;
          };
        });
      });

      nixosModules.default = import ./modules/nixos.nix { inherit self; };
      homeModules.default = import ./modules/homeManager.nix { inherit self; };
      homeManagerModules = self.homeModules;
    };
}
