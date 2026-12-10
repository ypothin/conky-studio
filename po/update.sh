#!/usr/bin/env bash
# Regenerates po/conky-studio.pot from the sources and merges it into every
# translation listed in po/LINGUAS. Run from anywhere: ./po/update.sh
set -euo pipefail
cd "$(dirname "$0")/.."
xgettext --no-git -L Rust --from-code=UTF-8 \
    '--keyword=tr!' '--keyword=trn!:1,2' '--keyword=n_!' \
    --add-comments=TRANSLATORS --package-name=conky-studio \
    --files-from=po/POTFILES -o po/conky-studio.pot
while read -r lang; do
    [ -z "$lang" ] && continue
    if [ -f "po/$lang.po" ]; then
        msgmerge --quiet --update --backup=none "po/$lang.po" po/conky-studio.pot
    else
        msginit --no-translator --locale="$lang" -i po/conky-studio.pot -o "po/$lang.po"
    fi
done < po/LINGUAS

# Compiled copies for development runs (`cargo run`): target/locale.
while read -r lang; do
    [ -z "$lang" ] && continue
    mkdir -p "target/locale/$lang/LC_MESSAGES"
    msgfmt --check -o "target/locale/$lang/LC_MESSAGES/conky-studio.mo" "po/$lang.po"
done < po/LINGUAS
