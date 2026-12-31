# `rpi`: the binary with its own config folder, beside a normal Pi install.
{
  lib,
  writeShellApplication,
  writeText,
  linkFarm,
  fd,
  ripgrep,
  wl-clipboard,
  nodejs,
  pi,
  # Written to settings.json once, when the user has none.
  settings ? { },
  # Skill name -> folder, linked into the skill folder of rpi.
  skills ? { },
}:
writeShellApplication {
  name = "rpi";
  runtimeEnv = {
    RPI_BIN = lib.getExe pi;
    RPI_TOOLS = lib.makeBinPath [
      fd
      ripgrep
      wl-clipboard
      # The Claude Code provider runs its bridge with it.
      nodejs
    ];
    RPI_SEED = lib.optionalString (settings != { }) (
      toString (writeText "rpi-settings.json" (builtins.toJSON settings))
    );
    RPI_SKILLS = toString (linkFarm "rpi-skills" skills);
  };
  text = builtins.readFile ./rpi.sh;
  meta.description = "pi_agent_rust with its own config folder";
}
