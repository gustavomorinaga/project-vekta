# Translating the game

Since 0.10.1 the port takes **translation packs**: a small folder with your texts, which the PC page lists beside the
game's own languages, for the menus and for the subtitles. A pack only replaces text. It changes no file of the game,
runs no script, and what it leaves out stays in the language it is based on. Voices and signs drawn on walls stay.

The translation packs are ENHANCEMENT: the PS3 game has no such thing.

**Which languages work.** The game's fonts hold the letters of its own six languages, which also write Portuguese,
Swedish and Finnish, and Danish and Norwegian with "ae" for the one letter they lack. For the packs the port adds the
letters of Polish, Russian, Ukrainian and Bulgarian, drawn to match the game's. Czech, Turkish, Hungarian, Greek,
Chinese, Japanese and Korean have letters that are still missing: they show as "?", and `check` below lists them.
Typographic quotes become straight ones, and both dashes look the same. Cyrillic text runs wider than English, so
look at the long menu rows first.

**Please share only what you wrote.** The game's own texts, in any language it was ever sold in, belong to its
owners. A pack holds your translation alone, and the port's pages neither host nor link the game's script.

## Playing with a pack

1. Put the pack's folder into `translations`, in the folder that holds `kz1hd_pc.ini`: `work/vfs` in the folder you
   built the game in, or `%APPDATA%\Project Vekta` when the setup program installed it and you did not choose
   portable. The result is, for example, `translations/pt-br/pack.ini` and `translations/pt-br/text.tsv`.
2. Start the game and open Options (or Pause), PC. Choose the pack in **Menu Language** and in **Subtitle Language**.
   The menus change at once and the subtitles when you close the menu. Subtitles are turned on in the game's own
   Options, Audio.

To remove a pack, choose another language and delete its folder. An update of the port keeps the packs.

## Making a pack

You need the port's folder, your own copy of the game built with it, and Python 3.10 or newer. The commands are for the
port's folder; on Windows write `py` in place of `python3`.

1. **Create the table.**

   ```
   python3 tools/translation.py new pt-br --name "Português (Brasil)"
   ```

   It writes `work/translations/pt-br/work.tsv`: a row per text of your own copy, with its name, the original, and an
   empty third column for yours. This table holds the game's texts, so it is for you only. `--base fr` puts the French
   texts there instead of the English ones; the texts you leave out are then shown in French.
2. **Translate the third column**, in a text editor or a spreadsheet (tab separated, UTF-8, no quotes added). Leave
   the first two as they are. You need not finish before you try it.
3. **Check it.**

   ```
   python3 tools/translation.py check pt-br
   ```

   It counts what is missing and lists broken codes, texts that are too long and letters the game lacks. A line that
   several voices say is there once for each: translate one, and the others get the same text.
4. **Export and play.**

   ```
   python3 tools/translation.py export pt-br
   ```

   The pack goes to `work/vfs/translations/pt-br`, without the originals. That folder is what you may share; `--out`
   writes it somewhere else. Choosing the language again on the PC page reads a new export's menu texts; its
   subtitles need a restart of the game.

Run `new` again after an update of the port: it adds the new texts and keeps your work. `new pt-br --from text.tsv`
starts from an existing pack.

## What the texts look like

| Name in the first column | What it is |
|---|---|
| `11_Sanchez_1` | a subtitle: story part, speaker, number. In a movie `\|` breaks the line |
| `$PauseMenu.Resume` | a text of the menus, objectives, tutorials or notices: table and key |
| `@Display Mode` | a text of the port's own pages, by its English |
| `trophy.07.name`, `trophy.07.detail` | a trophy's name and description |

- `<buttonimage ...>` draws a button and `<line>` starts a new line. Keep the first, move or drop the second.
- `%s` and `%i` are filled in by the game: keep each, in the same order. A text with others is not used.
- The texts of the port's own pages must not hold `;`, `|`, `$`, `<` or `>`.
- Short is good: a menu row does not grow, and a subtitle stays as long as the voice speaks.

`pack.ini` names the pack:

```
name = Português (Brasil)
code = pt-br
base = en
authors = your name
version = 0.1
```

`name` is what the PC page shows (the folder's name instead when it has letters the game lacks), `base` the game's
language under the pack (`en`, `en-gb`, `fr`, `es`, `de`, `it`, `nl`) and `code` your language's code, by which the
port finds its own pages' texts in the table below. The folder's name uses letters without accents, digits, `-`, `_` and `.`.

## Translating the port's own pages

The PC page and the Trophies page are the port's, not the game's, so their texts live in this repository and
everyone's help is welcome: [port/kz1hd/ui_text.tsv](../port/kz1hd/ui_text.tsv) has a row per text and a column per
language. Fill an empty column, or add one named by its code (`pt-br`), run `python3 tools/ui_text.py`, and open a pull
request with both files. An empty cell shows the English. A language only a pack has uses its column too, through the
pack's `code`. The columns take the same letters as a pack.

How the port puts the texts in: [dev/formats.md](dev/formats.md), `port/kz1hd/text_pack.h` and
`port/kz1hd/native_ppu/localizer.cpp`.
