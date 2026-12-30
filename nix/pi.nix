# The plain `pi` binary.
{
  lib,
  rustPlatform,
  gitSha ? null,
}:
rustPlatform.buildRustPackage {
  pname = "pi-agent-rust";
  version = (lib.importTOML ../Cargo.toml).package.version;

  src = lib.cleanSourceWith {
    src = lib.cleanSource ../.;
    # Changes in these do not need a rebuild.
    filter =
      path: _type:
      !(builtins.elem (lib.removePrefix (toString ../. + "/") (toString path)) [
        ".beads"
        ".github"
        "flake.lock"
        "flake.nix"
        "nix"
      ]);
  };

  cargoLock = {
    lockFile = ../Cargo.lock;
    outputHashes."loom-0.7.2" = "sha256-qjgx6rTMWLl5ZRgWDwYJE6Q0n3qeuXdkjL1JXTW+alo=";
  };

  buildFeatures = [
    "clipboard"
    "image-resize"
  ];
  # The program is in its own package, above the core and the terminal front-end.
  cargoBuildFlags = [
    "--package"
    "pi_cli"
    "--bin"
    "pi"
  ];

  env = {
    # Full LTO of this crate needs about 20 GB of memory.
    CARGO_PROFILE_RELEASE_LTO = "thin";
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16";
  }
  // lib.optionalAttrs (gitSha != null) { PI_BUILD_GIT_SHA = gitSha; };

  # The suite takes hours and needs a network and a terminal.
  doCheck = false;

  meta = {
    description = "Native AI coding agent CLI";
    homepage = "https://github.com/Dicklesworthstone/pi_agent_rust";
    mainProgram = "pi";
    platforms = lib.platforms.linux;
  };
}
