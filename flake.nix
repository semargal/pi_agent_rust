{
  description = "rpi: pi_agent_rust with the changes of this fork";

  # No `follows` for nixpkgs in a consumer: every machine then shares one build.
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      inherit (nixpkgs) lib;
      eachSystem =
        f:
        lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ (import rust-overlay) ];
            }
          )
        );
      toolchain = pkgs: pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
    in
    {
      packages = eachSystem (pkgs: rec {
        pi = pkgs.callPackage ./nix/pi.nix {
          rustPlatform = pkgs.makeRustPlatform {
            cargo = toolchain pkgs;
            rustc = toolchain pkgs;
          };
          gitSha = self.rev or null;
        };
        rpi = pkgs.callPackage ./nix/rpi.nix {
          inherit pi;
          # Explicit: nixpkgs has a package named `skills`.
          settings = { };
          skills = { };
        };
        default = rpi;
      });

      devShells = eachSystem (pkgs: {
        default = pkgs.mkShell { packages = [ (toolchain pkgs) pkgs.just pkgs.nodejs ]; };
      });

      nixosModules.default = import ./nix/module.nix self;
    };
}
