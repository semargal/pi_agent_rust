self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.rpi;
in
{
  options.programs.rpi = {
    enable = lib.mkEnableOption "rpi, a terminal coding agent";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.rpi;
      defaultText = lib.literalMD "the `rpi` package of this flake";
      description = "The rpi package. It must accept `settings` and `skills` in `override`.";
    };

    settings = lib.mkOption {
      type = (pkgs.formats.json { }).type;
      default = { };
      example = {
        editor_mode = "helix";
        prompt_suggestions = true;
      };
      description = ''
        First settings of a user. rpi writes them to
        `~/.config/rpi/settings.json` when that file does not exist, and never
        again, because rpi changes the file itself. The file is world-readable
        in the Nix store: put no secrets here.
      '';
    };

    skills = lib.mkOption {
      type = lib.types.attrsOf lib.types.path;
      default = { };
      example = lib.literalExpression "{ xp = ./skills/xp; }";
      description = ''
        Skill name and folder. rpi links them into `~/.config/rpi/skills` when
        it starts. A skill that the user put there with the same name stays.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ (cfg.package.override { inherit (cfg) settings skills; }) ];
  };
}
