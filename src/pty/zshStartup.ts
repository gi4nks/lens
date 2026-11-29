import fs from 'node:fs';
import path from 'node:path';

function quoteShell(value: string): string {
  return `'${value.replace(/'/g, `'\\''`)}'`;
}

/** Build a temporary ZDOTDIR that chains the user's startup files, then adds Lens hooks. */
export function writeZshStartupFiles(zdotdir: string, userZdotdir: string): void {
  fs.mkdirSync(zdotdir, { recursive: true });
  const lensDir = path.resolve(zdotdir);
  const userDir = path.resolve(userZdotdir);

  for (const file of ['.zshenv', '.zprofile', '.zshrc', '.zlogin', '.zlogout']) {
    const hook = file === '.zshrc' ? `
stty -echo -icrnl
export CLICOLOR=1
alias ls='ls -G -h'
alias grep='grep --color=auto'
autoload -Uz add-zsh-hook
_lens_precmd() {
  local lens_exit_code=$?
  printf '\\033]7;%s\\007' "$PWD"
  printf '\\033]9001;exitCode=%d\\007' "$lens_exit_code"
}
_lens_chpwd() { printf '\\033]7;%s\\007' "$PWD" }
add-zsh-hook precmd _lens_precmd
add-zsh-hook chpwd _lens_chpwd
stty -echo -icrnl
` : '';
    const startupState = file === '.zshenv' ? `typeset -g _lens_zdotdir=${quoteShell(lensDir)}
typeset -g _lens_user_zdotdir=${quoteShell(userDir)}
export ZDOTDIR="$_lens_user_zdotdir"
if [[ -r "$ZDOTDIR/.zshenv" ]]; then
  source "$ZDOTDIR/.zshenv"
fi
_lens_user_zdotdir="$ZDOTDIR"
export ZDOTDIR="$_lens_zdotdir"
` : `export ZDOTDIR="$_lens_user_zdotdir"
if [[ -r "$ZDOTDIR/${file}" ]]; then
  source "$ZDOTDIR/${file}"
fi
${file === '.zshrc' ? '_lens_user_zdotdir="$ZDOTDIR"\n' : ''}
export ZDOTDIR="$_lens_zdotdir"
`;
    const content = `
${startupState}
${hook}${file === '.zshrc' ? '\nexport ZDOTDIR="$_lens_user_zdotdir"\n' : ''}`;
    fs.writeFileSync(path.join(lensDir, file), content);
  }
}
