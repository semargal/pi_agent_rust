export PI_CODING_AGENT_DIR="${RPI_CODING_AGENT_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/rpi}"
# OpenCode streaming needs a Node/Bun watchdog; rpi uses the CLI transport.
export OPENCODE_PI_STREAM="${OPENCODE_PI_STREAM:-0}"
# The user's own tools come first.
export PATH="$PATH:$RPI_TOOLS"

if [[ -n $RPI_SEED && ! -e $PI_CODING_AGENT_DIR/settings.json ]]; then
  mkdir -p "$PI_CODING_AGENT_DIR"
  install -m 0600 "$RPI_SEED" "$PI_CODING_AGENT_DIR/settings.json"
fi

# Only links into an rpi-skills store folder are ours to change.
skill_dir=$PI_CODING_AGENT_DIR/skills
for link in "$skill_dir"/*; do
  if [[ -L $link && $(readlink "$link") == /nix/store/*-rpi-skills/* && ! -e $RPI_SKILLS/${link##*/} ]]; then
    rm -f "$link"
  fi
done
for skill in "$RPI_SKILLS"/*; do
  [[ -e $skill ]] || continue
  link=$skill_dir/${skill##*/}
  if [[ -L $link && $(readlink "$link") == /nix/store/*-rpi-skills/* ]] || [[ ! -e $link && ! -L $link ]]; then
    [[ -L $link && $(readlink "$link") == "$skill" ]] && continue
    mkdir -p "$skill_dir"
    ln -sfn "$skill" "$link" || echo "rpi: cannot link the skill ${skill##*/}" >&2
  fi
done

bin=$RPI_BIN
unset RPI_BIN RPI_TOOLS RPI_SEED RPI_SKILLS

if [[ ! -t 0 || ! -t 1 ]]; then
  exec "$bin" "$@"
fi

# Follow the light or dark setting of the desktop, unless --theme is given.
system_theme=1
for arg in "$@"; do
  case "$arg" in
    --) break ;;
    --theme | --theme=*) system_theme=0 ;;
  esac
done
if [[ $system_theme == 1 ]]; then
  appearance=$(busctl --user --timeout=1s call org.freedesktop.portal.Desktop \
    /org/freedesktop/portal/desktop org.freedesktop.portal.Settings Read \
    ss org.freedesktop.appearance color-scheme 2>/dev/null) || appearance=""
  case "$appearance" in
    *'u 1') export COLORFGBG='15;0' ;;
    *'u 2') export COLORFGBG='0;15' ;;
  esac
else
  export RPI_MANUAL_THEME=1
fi

# Theme reports must be off after a crash too, or they reach the shell as text.
reset='\033[?2031l'
if [[ ${RPI_STEADY_CURSOR:-1} == 1 ]]; then
  printf '\033[6 q' >&2
  reset+='\033[0 q'
fi
trap 'printf "%b" "$reset" >&2' EXIT
"$bin" "$@"
