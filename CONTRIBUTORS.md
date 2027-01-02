# Contributors

Project Vekta is maintained by gustavomorinaga. Thanks to everyone who helped:

- **Code:** undecuple (the Project Helghast and Project Pyrrhus ports, and their work taken in here, credited in
  [NOTICE.md](NOTICE.md) and in each patch's header; pull request #69: the install page for players and the README's
  split into player and developer parts); Sami Enazi (the inFAMOUS 2 PC port, whose RecompLauncher
  achievements bridge gave ours its shape); Ripalda (the Recomp Achievements SDK the bridge is built on); DarkGenius
  (pull request #211: a copy of the European disc whose EBOOT was signed again for an older system software is taken,
  and "Use my RPCS3 install" finds the European disc kept as an installed folder); MarkPremier
  (pull requests #256 and #257: the PS2 style options for muzzle flashes, foliage, glows and reflections);
  Simon3Sarkis ([another Killzone HD PC port](https://github.com/Simon3Sarkis/killzone-hd-pc-recomp), whose feels for a
  DualSense's triggers are used here).
- **Testing and bug reports:** Strawman97 (Windows and AMD reports: issues #17, #18, #19, #94, and #193, an update of
  a moved portable install), MarkPremier (#93, the PS2 game's
  muzzle flash), undecuple (#27), Dizzee112 (issue #129, the Level 1 crash on AMD
  graphics cards on Windows: tested four builds and sent the logs and crash reports that found the cause and confirmed
  the fix), FakeItalianFella (issue #67: confirmed that 0.5.3 builds and runs from an RPCS3 install, and reported the
  stutter on a 144 Hz VRR screen), nbesnerson (#195, the Linux build failing in a folder whose path has a space),
  rojakman (#199, a random freeze, with logs), Autoxguy (#202, building from a European disc image, and the shader
  stutter of a first run), InfxniteWrlds (#208, the crash with Intel graphics on Windows), icoshee (#209, the start
  crash on Steam Deck: tested the fixed builds), CLANKY15 (#213, building on a Steam Deck OLED, and the clue about the
  game folder inside the port folder), effaceur17 (#219, progress not loaded back with the European edition: tested the
  fixed build), jackandrin (#233, the freeze on Snapdragon laptops: tested the workaround and the fixed build),
  JavaDaVinci (#240, held keys stopping the player on Wayland: found a workaround and tested the fixed build), Lagahan
  (#246, the freeze in "Vekta Evacuates": played the rest of the game on a test build, and reported how "borderless"
  behaves on Windows), Rayaxar (#266, the same freeze: tested the fixed build), Jekuru (#272, the same freeze at a
  ladder: tested the fixed build, and warned other players about a harmful command posted there), M05F37 (#272, a
  support package of that freeze), LegitPavilion (#276, that freeze in the last mission, with a support package),
  bhlaab (#281, that freeze on a ladder, with a support package), JoJo2498 (#280, the weapon's uneven movement, with a
  log), DRPC87 (#121, the PC settings page scrolling too fast with the mouse).
- **Reports from the launchers and by message:** on Quiver, Cha0z (the PC settings page hard to use with the mouse),
  Marcio733 (60 fps on an Intel UHD 730, and the setting that gets there), eliasggs and ddorpjsqska88-hub (the whole
  game played, and how it ran), Dregomz (stutter on an RTX 5060) and Danonymous83 (the launcher picking the wrong
  download). Thanks also to every player who sent a report or a log through RecompLauncher, where reports carry no
  name, and to those who wrote by email or private message: several fixes started there.
- **Ideas and requests:** shepardcomander (#192, online multiplayer), DarthRazdor (#207, suggestions for the
  game's AI), Dan300087 (#218, an Android version, with a device offered for tests), dwells-git (#218, a macOS version),
  Laguna794 (#238, bigger subtitles), Krejsy (#248, the story in co-op), JoJo2498 (#279, choosing the controls),
  Simon3Sarkis (author of
  [another Killzone HD PC port](https://github.com/Simon3Sarkis/killzone-hd-pc-recomp) and of a toolkit for PS3 ports:
  ideas for later versions, and his source code offered for use here).
- **The recompiler:** ps3recomp by sp00nznet and its contributors, the base this port is built on
  ([third_party/ps3recomp](third_party/ps3recomp)).

Every component, its author and its licence: [NOTICE.md](NOTICE.md). To contribute:
[.github/CONTRIBUTING.md](.github/CONTRIBUTING.md). Anyone whose report or change is used is added here; say so in
the pull request or issue if you would rather not be listed.
