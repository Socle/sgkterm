# Changelog

## [0.13.1](https://github.com/Socle/sgkterm/compare/v0.13.0...v0.13.1) (2026-12-31)


### Bug Fixes

* let an agent leave a shell without a click ([#113](https://github.com/Socle/sgkterm/issues/113)) ([f3dba93](https://github.com/Socle/sgkterm/commit/f3dba9340a3d0cf461f0ac884f043fdf59d8e817))
* never add a command of an agent to what you typed ([f3dba93](https://github.com/Socle/sgkterm/commit/f3dba9340a3d0cf461f0ac884f043fdf59d8e817))
* read a right-hand prompt as nothing typed ([f3dba93](https://github.com/Socle/sgkterm/commit/f3dba9340a3d0cf461f0ac884f043fdf59d8e817))

## [0.13.0](https://github.com/Socle/sgkterm/compare/v0.12.0...v0.13.0) (2026-12-30)


### Features

* follow the commands of servers without asking for notifications ([cef96a8](https://github.com/Socle/sgkterm/commit/cef96a8eec4cd698fa02b767c4eba6b737786f3a))


### Bug Fixes

* ask before a command of an agent that changes the machine ([cef96a8](https://github.com/Socle/sgkterm/commit/cef96a8eec4cd698fa02b767c4eba6b737786f3a))
* end the trust of an agent when its tab or pane closes ([cef96a8](https://github.com/Socle/sgkterm/commit/cef96a8eec4cd698fa02b767c4eba6b737786f3a))
* end the trust of an agent when its tab or pane closes ([#111](https://github.com/Socle/sgkterm/issues/111)) ([cef96a8](https://github.com/Socle/sgkterm/commit/cef96a8eec4cd698fa02b767c4eba6b737786f3a))
* mark the tab where commands of an agent run without a click ([cef96a8](https://github.com/Socle/sgkterm/commit/cef96a8eec4cd698fa02b767c4eba6b737786f3a))
* number shared panes from 1 again once nothing is shared ([cef96a8](https://github.com/Socle/sgkterm/commit/cef96a8eec4cd698fa02b767c4eba6b737786f3a))
* run df -i and grep -i without a click on a trusted pane ([cef96a8](https://github.com/Socle/sgkterm/commit/cef96a8eec4cd698fa02b767c4eba6b737786f3a))
* say above the tabs that notifications are refused ([cef96a8](https://github.com/Socle/sgkterm/commit/cef96a8eec4cd698fa02b767c4eba6b737786f3a))
* say once why a command of an agent can only be copied ([cef96a8](https://github.com/Socle/sgkterm/commit/cef96a8eec4cd698fa02b767c4eba6b737786f3a))
* tell apart stopping a share and asking each time again ([cef96a8](https://github.com/Socle/sgkterm/commit/cef96a8eec4cd698fa02b767c4eba6b737786f3a))

## [0.12.0](https://github.com/Socle/sgkterm/compare/v0.11.0...v0.12.0) (2026-12-30)


### Features

* let AI agents work with the terminals you share ([#109](https://github.com/Socle/sgkterm/issues/109)) ([54c72e7](https://github.com/Socle/sgkterm/commit/54c72e7f6e26d2c3ecfeda46cceea69d96a2882d))
* let an agent ask to stop what runs with Ctrl+C ([54c72e7](https://github.com/Socle/sgkterm/commit/54c72e7f6e26d2c3ecfeda46cceea69d96a2882d))
* let an AI agent read shared panes and propose commands (MCP) ([54c72e7](https://github.com/Socle/sgkterm/commit/54c72e7f6e26d2c3ecfeda46cceea69d96a2882d))
* notify when an agent waits for an answer ([54c72e7](https://github.com/Socle/sgkterm/commit/54c72e7f6e26d2c3ecfeda46cceea69d96a2882d))
* open servers, tags or folders an agent asks for, in one tab ([54c72e7](https://github.com/Socle/sgkterm/commit/54c72e7f6e26d2c3ecfeda46cceea69d96a2882d))
* propose a command for several panes, answered in one card ([54c72e7](https://github.com/Socle/sgkterm/commit/54c72e7f6e26d2c3ecfeda46cceea69d96a2882d))
* run all but risky commands without a click on chosen panes ([54c72e7](https://github.com/Socle/sgkterm/commit/54c72e7f6e26d2c3ecfeda46cceea69d96a2882d))

## [0.11.0](https://github.com/Socle/sgkterm/compare/v0.10.0...v0.11.0) (2026-12-30)


### Features

* a line under the terminal says why commands cannot be gone through ([fc6beb4](https://github.com/Socle/sgkterm/commit/fc6beb4f118e9db4ed58c8907d005f5a93e4cb33))
* ask for a Kerberos ticket before opening a directory server ([fc6beb4](https://github.com/Socle/sgkterm/commit/fc6beb4f118e9db4ed58c8907d005f5a93e4cb33))
* ask for a Kerberos ticket before opening a directory server ([#108](https://github.com/Socle/sgkterm/issues/108)) ([fc6beb4](https://github.com/Socle/sgkterm/commit/fc6beb4f118e9db4ed58c8907d005f5a93e4cb33))


### Bug Fixes

* ask no ticket for a server that does not answer ([fc6beb4](https://github.com/Socle/sgkterm/commit/fc6beb4f118e9db4ed58c8907d005f5a93e4cb33))
* **deps:** update dependency sparkle-project/sparkle to v2.11.1 ([#98](https://github.com/Socle/sgkterm/issues/98)) ([bd47c9c](https://github.com/Socle/sgkterm/commit/bd47c9c514848682d5ff0b6abb51e66fa1ae9c63))
* **deps:** update russh to 0.67.1, with its security fixes ([#104](https://github.com/Socle/sgkterm/issues/104)) ([83e8776](https://github.com/Socle/sgkterm/commit/83e877676ac646634571160e7b33820749914e15))
* **deps:** update zbus to releases that keep reading from D-Bus ([b348fef](https://github.com/Socle/sgkterm/commit/b348feff608f583d0d9d543bf87371265b071f2b))
* keep renewing the ticket after an unreachable realm ([fc6beb4](https://github.com/Socle/sgkterm/commit/fc6beb4f118e9db4ed58c8907d005f5a93e4cb33))
* leave out of a copied output the mark zsh adds after it ([#100](https://github.com/Socle/sgkterm/issues/100)) ([b348fef](https://github.com/Socle/sgkterm/commit/b348feff608f583d0d9d543bf87371265b071f2b))

## [0.10.0](https://github.com/Socle/sgkterm/compare/v0.9.0...v0.10.0) (2026-12-23)


### Features

* a bar beside a terminal shows where the view is in its history, ([4ed60e9](https://github.com/Socle/sgkterm/commit/4ed60e9cd80a61a6dabb27f9b75cd3ae492057ea))
* go from a command to the one before or after in the history, and copy it or its output ([#95](https://github.com/Socle/sgkterm/issues/95)) ([4ed60e9](https://github.com/Socle/sgkterm/commit/4ed60e9cd80a61a6dabb27f9b75cd3ae492057ea))
* local terminals tell of commands over 30 seconds as usual; for ([4ed60e9](https://github.com/Socle/sgkterm/commit/4ed60e9cd80a61a6dabb27f9b75cd3ae492057ea))
* on Linux, SGKterm asks its repository whether a newer version is ([4ed60e9](https://github.com/Socle/sgkterm/commit/4ed60e9cd80a61a6dabb27f9b75cd3ae492057ea))
* programs that ask, with the kitty keyboard protocol, are told ([4ed60e9](https://github.com/Socle/sgkterm/commit/4ed60e9cd80a61a6dabb27f9b75cd3ae492057ea))
* the list of shortcuts is grouped under the headings of the menus ([4ed60e9](https://github.com/Socle/sgkterm/commit/4ed60e9cd80a61a6dabb27f9b75cd3ae492057ea))
* the mouse selects what a command wrote, and takes the cursor where ([4ed60e9](https://github.com/Socle/sgkterm/commit/4ed60e9cd80a61a6dabb27f9b75cd3ae492057ea))


### Bug Fixes

* a newer version is told of on a system that is not in English, ([4ed60e9](https://github.com/Socle/sgkterm/commit/4ed60e9cd80a61a6dabb27f9b75cd3ae492057ea))
* a picture is drawn at its own size, not stretched to the cells it ([4ed60e9](https://github.com/Socle/sgkterm/commit/4ed60e9cd80a61a6dabb27f9b75cd3ae492057ea))
* **deps:** update dependency krb5/krb5 to v1.22.5 ([#86](https://github.com/Socle/sgkterm/issues/86)) ([834bb7c](https://github.com/Socle/sgkterm/commit/834bb7c6cc708606f28f490f987b9ed1e37a900a))
* files can be sent again under Linux, where the window of the system ([cbf8d5f](https://github.com/Socle/sgkterm/commit/cbf8d5f415c80b61d59ef4b24fce5cb467bc2294))
* GPUI comes from crates.io, since Zed no longer carries it ([#89](https://github.com/Socle/sgkterm/issues/89)) ([0a9586c](https://github.com/Socle/sgkterm/commit/0a9586ca579bc5fdfbb5bf44b95a067b91a679ff))
* notifications bear the logo of SGKterm and open it, on macOS by asking the right in time and on Linux by naming the application ([#94](https://github.com/Socle/sgkterm/issues/94)) ([2778eca](https://github.com/Socle/sgkterm/commit/2778eca67770b9319373b691782ee573c995f701))
* pictures sent in parts are shown, as imgcat sends them unless told ([4ed60e9](https://github.com/Socle/sgkterm/commit/4ed60e9cd80a61a6dabb27f9b75cd3ae492057ea))
* Save in a page of the settings is greyed when there is nothing to ([2778eca](https://github.com/Socle/sgkterm/commit/2778eca67770b9319373b691782ee573c995f701))
* selecting in a terminal scrolls its history, by dragging past an edge or with the wheel ([#90](https://github.com/Socle/sgkterm/issues/90)) ([cbf8d5f](https://github.com/Socle/sgkterm/commit/cbf8d5f415c80b61d59ef4b24fce5cb467bc2294))
* the ticket is renewed from half of its life, to outlast a sleep of the computer ([#92](https://github.com/Socle/sgkterm/issues/92)) ([f968435](https://github.com/Socle/sgkterm/commit/f968435eaf5f21a851b1c8d792b80fed00c616c4))

## [0.9.0](https://github.com/Socle/sgkterm/compare/v0.8.2...v0.9.0) (2026-12-17)


### Features

* a sudo password kept in the vault has a scope: every server, or chosen tags and servers ([#72](https://github.com/Socle/sgkterm/issues/72)) ([340b766](https://github.com/Socle/sgkterm/commit/340b7669fd76a4d917672346d745197b66ffe5d3))
* the list of filing rules re-applies the rules chosen, or all of them, to servers wherever they are filed ([#71](https://github.com/Socle/sgkterm/issues/71)) ([5dc5231](https://github.com/Socle/sgkterm/commit/5dc5231a7318b086d23e5831b0f6c955d59b08b7))
* the list of shortcuts is searched by the name of an action or by ([7c37aa3](https://github.com/Socle/sgkterm/commit/7c37aa3d6927002688c4b3f132e077751071abb6))
* the list of shortcuts is searched by the name of an action or by its shortcut ([#77](https://github.com/Socle/sgkterm/issues/77)) ([7c37aa3](https://github.com/Socle/sgkterm/commit/7c37aa3d6927002688c4b3f132e077751071abb6))
* the settings are gathered in one page, with categories and a search ([#78](https://github.com/Socle/sgkterm/issues/78)) ([da07ae1](https://github.com/Socle/sgkterm/commit/da07ae1c61638e583518426690e00da7d62c56ed))
* the size of the text of the terminals can be changed, from the ([95c2b65](https://github.com/Socle/sgkterm/commit/95c2b65db8d2e44f15771ee8f56781409c153323))
* the size of the text of the terminals can be changed, from the View menu or the keyboard ([#75](https://github.com/Socle/sgkterm/issues/75)) ([95c2b65](https://github.com/Socle/sgkterm/commit/95c2b65db8d2e44f15771ee8f56781409c153323))
* the window can be closed from the Window menu, with Alt+F4 on ([163e754](https://github.com/Socle/sgkterm/commit/163e7544463d6d04897f7fb957a6f85b0a2bc9f0))
* the window goes full screen with the shortcut of its system, ([163e754](https://github.com/Socle/sgkterm/commit/163e7544463d6d04897f7fb957a6f85b0a2bc9f0))
* the window goes full screen with the shortcut of its system, Control-Command-F or F11 ([#76](https://github.com/Socle/sgkterm/issues/76)) ([163e754](https://github.com/Socle/sgkterm/commit/163e7544463d6d04897f7fb957a6f85b0a2bc9f0))


### Bug Fixes

* a new pane offers the palette to find a server, instead of leaving ([cbd3707](https://github.com/Socle/sgkterm/commit/cbd3707bb5422dffad399a4248e9011dd3d24f98)), closes [#70](https://github.com/Socle/sgkterm/issues/70)
* a new pane offers the palette to find a server, instead of leaving for the home page ([#74](https://github.com/Socle/sgkterm/issues/74)) ([cbd3707](https://github.com/Socle/sgkterm/commit/cbd3707bb5422dffad399a4248e9011dd3d24f98))
* Delete removes a shortcut in the list, Backspace edits the search ([7c37aa3](https://github.com/Socle/sgkterm/commit/7c37aa3d6927002688c4b3f132e077751071abb6)), closes [#66](https://github.com/Socle/sgkterm/issues/66)
* the commands that act on a terminal are greyed out on the home ([da07ae1](https://github.com/Socle/sgkterm/commit/da07ae1c61638e583518426690e00da7d62c56ed))

## [0.8.2](https://github.com/Socle/sgkterm/compare/v0.8.1...v0.8.2) (2026-12-14)


### Bug Fixes

* the macOS application builds again with Sparkle 2.11.0 ([#64](https://github.com/Socle/sgkterm/issues/64)) ([31490df](https://github.com/Socle/sgkterm/commit/31490df6ee805b58d8ca9b14577bb6a46a4f825f))

## [0.8.1](https://github.com/Socle/sgkterm/compare/v0.8.0...v0.8.1) (2026-12-14)


### Bug Fixes

* "Use by default" is coloured after adding a new identity ([f7ad7d8](https://github.com/Socle/sgkterm/commit/f7ad7d8d4c557277d15aff95ef66485808e3b83a))
* identity buttons stay coloured, and the palette finds identity lines by address ([#63](https://github.com/Socle/sgkterm/issues/63)) ([f7ad7d8](https://github.com/Socle/sgkterm/commit/f7ad7d8d4c557277d15aff95ef66485808e3b83a))
* Renovate leaves the vendored ldap3 alone ([#58](https://github.com/Socle/sgkterm/issues/58)) ([d8df105](https://github.com/Socle/sgkterm/commit/d8df1057a0a1db1aac4e48fce182378003fc80f9))
* Renovate leaves the vendored ldap3 alone, which it started to read ([d8df105](https://github.com/Socle/sgkterm/commit/d8df1057a0a1db1aac4e48fce182378003fc80f9))

## [0.8.0](https://github.com/Socle/sgkterm/compare/v0.7.0...v0.8.0) (2026-12-11)


### Features

* Linux tells once that the package manager offers a newer version ([df24629](https://github.com/Socle/sgkterm/commit/df246292aa068115ae0ca17f5b9f35dc6c6b7b29))
* middle button paste, kept home search, Renovate fix and p521 update ([#47](https://github.com/Socle/sgkterm/issues/47)) ([df24629](https://github.com/Socle/sgkterm/commit/df246292aa068115ae0ca17f5b9f35dc6c6b7b29))
* the middle button pastes what was selected last, and copying ([df24629](https://github.com/Socle/sgkterm/commit/df246292aa068115ae0ca17f5b9f35dc6c6b7b29))
* updates are looked for twice a day on macOS and Linux ([df24629](https://github.com/Socle/sgkterm/commit/df246292aa068115ae0ca17f5b9f35dc6c6b7b29))
* with nothing selected, the middle button pastes the clipboard ([df24629](https://github.com/Socle/sgkterm/commit/df246292aa068115ae0ca17f5b9f35dc6c6b7b29))


### Bug Fixes

* **deps:** update gpui to v1.32.0 ([#51](https://github.com/Socle/sgkterm/issues/51)) ([0f56474](https://github.com/Socle/sgkterm/commit/0f56474eb4b2cdbbffb08c06db94ce4af907ba0f))
* **deps:** update rust dependencies ([#54](https://github.com/Socle/sgkterm/issues/54)) ([0c43afe](https://github.com/Socle/sgkterm/commit/0c43afe0662960ec5ac6e1d1cbea23a30ba816df))
* p521 is raised to the release that no longer leaks keys signing a ([df24629](https://github.com/Socle/sgkterm/commit/df246292aa068115ae0ca17f5b9f35dc6c6b7b29))
* Renovate renews the lockfile again, its option is spelled ([df24629](https://github.com/Socle/sgkterm/commit/df246292aa068115ae0ca17f5b9f35dc6c6b7b29))
* the FreeIPA test image is pinned to the build the tag points at ([0cf2ee6](https://github.com/Socle/sgkterm/commit/0cf2ee6c8ba51f18bcb899a1b23e35b69c969864))
* the middle button pastes a clipboard copied after the last ([df24629](https://github.com/Socle/sgkterm/commit/df246292aa068115ae0ca17f5b9f35dc6c6b7b29))
* the search of the home page is kept when coming back from a tab ([df24629](https://github.com/Socle/sgkterm/commit/df246292aa068115ae0ca17f5b9f35dc6c6b7b29))

## [0.7.0](https://github.com/Socle/sgkterm/compare/v0.6.0...v0.7.0) (2026-12-10)


### Features

* a click beside a form closes it, after a warning when it holds ([24c8bf4](https://github.com/Socle/sgkterm/commit/24c8bf44eadd916e75ee72adc5d6d68b6f7bae37))
* a list of identities seen from a server or a folder can make one ([24c8bf4](https://github.com/Socle/sgkterm/commit/24c8bf44eadd916e75ee72adc5d6d68b6f7bae37))
* a server can be duplicated into the form of a new server ([24c8bf4](https://github.com/Socle/sgkterm/commit/24c8bf44eadd916e75ee72adc5d6d68b6f7bae37))
* SSH agent per server, themes, fonts, identities and form clicks ([#44](https://github.com/Socle/sgkterm/issues/44)) ([24c8bf4](https://github.com/Socle/sgkterm/commit/24c8bf44eadd916e75ee72adc5d6d68b6f7bae37))
* the font of the terminals can be chosen from a list with a preview ([24c8bf4](https://github.com/Socle/sgkterm/commit/24c8bf44eadd916e75ee72adc5d6d68b6f7bae37))
* the SSH agent can be chosen for a server, a folder or all servers ([24c8bf4](https://github.com/Socle/sgkterm/commit/24c8bf44eadd916e75ee72adc5d6d68b6f7bae37))
* themes can be edited, renamed and made see-through, and iTerm ([24c8bf4](https://github.com/Socle/sgkterm/commit/24c8bf44eadd916e75ee72adc5d6d68b6f7bae37))


### Bug Fixes

* a key held down repeats on macOS instead of offering accents ([24c8bf4](https://github.com/Socle/sgkterm/commit/24c8bf44eadd916e75ee72adc5d6d68b6f7bae37))
* the bundle gate carries the licences of the fonts shipped ([24c8bf4](https://github.com/Socle/sgkterm/commit/24c8bf44eadd916e75ee72adc5d6d68b6f7bae37))
* the Kerberos ticket window says when the password is already kept ([24c8bf4](https://github.com/Socle/sgkterm/commit/24c8bf44eadd916e75ee72adc5d6d68b6f7bae37))

## [0.6.0](https://github.com/Socle/sgkterm/compare/v0.5.1...v0.6.0) (2026-12-07)


### Features

* a session joining a tmux session says when another client is already attached ([#41](https://github.com/Socle/sgkterm/issues/41)) ([766d312](https://github.com/Socle/sgkterm/commit/766d312e7b70baf8c43070bfb8ba80b37ea4dd4a))
* a session that ended can be opened again ([#39](https://github.com/Socle/sgkterm/issues/39)) ([93124a0](https://github.com/Socle/sgkterm/commit/93124a0df5d6f649fa76ada2d6dde0e5f3ef1b49))
* closing a tab or pane asks whether to end its tmux session on the server ([#42](https://github.com/Socle/sgkterm/issues/42)) ([61d3866](https://github.com/Socle/sgkterm/commit/61d386647727ce5db50ce012f5970ffc7d1e3c3d))
* the folders of the left panel can be collapsed ([#38](https://github.com/Socle/sgkterm/issues/38)) ([7140569](https://github.com/Socle/sgkterm/commit/7140569ec2a53b387519c18ae36d5dded7ae4eea))


### Bug Fixes

* the FreeIPA test image is pinned by version tag so its digest keeps resolving ([#43](https://github.com/Socle/sgkterm/issues/43)) ([1970c7d](https://github.com/Socle/sgkterm/commit/1970c7d7eb023b85b4c91672cfa24df344b9bc18))
* the mark that a form goes on below no longer changes the size of the window ([#37](https://github.com/Socle/sgkterm/issues/37)) ([dc0bd84](https://github.com/Socle/sgkterm/commit/dc0bd84c2cab9b30a3c23a711b385665af229470))

## [0.5.1](https://github.com/Socle/sgkterm/compare/v0.5.0...v0.5.1) (2026-12-07)


### Bug Fixes

* an identity made from a server or folder not saved yet waits for it ([#31](https://github.com/Socle/sgkterm/issues/31)) ([d219d40](https://github.com/Socle/sgkterm/commit/d219d4019136f4e5395273e861927ccb4f63f785))
* Connect with… is offered in the side panel of a server too ([#32](https://github.com/Socle/sgkterm/issues/32)) ([7f5bff7](https://github.com/Socle/sgkterm/commit/7f5bff7324dacb6ff7d94b158ecb36db013e6bdf))

## [0.5.0](https://github.com/Socle/sgkterm/compare/v0.4.0...v0.5.0) (2026-12-06)


### Features

* named identities ([#28](https://github.com/Socle/sgkterm/issues/28)) ([a43d575](https://github.com/Socle/sgkterm/commit/a43d575ba37eb13bb8ba117bdaeecd5fb1fa7e78))
* named identities, kept for the whole organisation, a folder or a ([a43d575](https://github.com/Socle/sgkterm/commit/a43d575ba37eb13bb8ba117bdaeecd5fb1fa7e78))
* the time before the vault locks is a setting, and can be turned ([7ed7859](https://github.com/Socle/sgkterm/commit/7ed7859582778140ce3217e3edf045a7a7ce4480))
* the time before the vault locks is a setting, and can be turned off ([#30](https://github.com/Socle/sgkterm/issues/30)) ([7ed7859](https://github.com/Socle/sgkterm/commit/7ed7859582778140ce3217e3edf045a7a7ce4480))

## [0.4.0](https://github.com/Socle/sgkterm/compare/v0.3.0...v0.4.0) (2026-12-05)


### ⚠ BREAKING CHANGES

* update every computer before setting a variable or recording several commands for one server or folder. Earlier versions cannot read such an organisation.

### Features

* ask for Touch ID wherever the vault is opened, and show what is ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* ask variables and commands one a line, and say what password is ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* choose what goes with a deleted folder ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* edit servers and folders in four tabs ([#24](https://github.com/Socle/sgkterm/issues/24)) ([723e296](https://github.com/Socle/sgkterm/commit/723e296aa0b865933cce908c4592a0a11f3641ee))
* erase a kept password when the edit is saved, and mark the tab ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* export part of the inventory and snippets to a file, and import it ([#27](https://github.com/Socle/sgkterm/issues/27)) ([37cdb10](https://github.com/Socle/sgkterm/commit/37cdb109437931f4d5f5925529344e41a690c791))
* keep a password even before the vault is open or created ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* keep a password for a folder or a server and an account ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* list the vault by kind, with a search and its settings apart ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* offer the password of a server or a folder at sudo ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* propose the closed vault as soon as a connection wants a secret ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* replace the changed key of a server from the window ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* say which passwords are kept while the vault is closed ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))
* variables for the sessions of a server or a folder ([#26](https://github.com/Socle/sgkterm/issues/26)) ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))


### Bug Fixes

* a right click on a folder outlines and selects it ([5398ab6](https://github.com/Socle/sgkterm/commit/5398ab6624e4dd622c4dfd2a14cce8172dfeefa6))

## [0.3.0](https://github.com/Socle/sgkterm/compare/v0.2.0...v0.3.0) (2026-12-05)


### Features

* tag rules, and tags coloured by where they come from ([8efa7d6](https://github.com/Socle/sgkterm/commit/8efa7d67edcda0244e297f8f3706761c2f344405))


### Bug Fixes

* keep the list of several choices off the buttons and give it a way to close ([8efa7d6](https://github.com/Socle/sgkterm/commit/8efa7d67edcda0244e297f8f3706761c2f344405))

## [0.2.0](https://github.com/Socle/sgkterm/compare/v0.1.0...v0.2.0) (2026-12-04)


### Features

* rules of several groups, folder menu and key file picker ([#18](https://github.com/Socle/sgkterm/issues/18)) ([ad00bc0](https://github.com/Socle/sgkterm/commit/ad00bc00194de9578b6c446fcc868a3f04aa4c03))


### Bug Fixes

* build the Linux packages as the published edition ([#19](https://github.com/Socle/sgkterm/issues/19)) ([45868d9](https://github.com/Socle/sgkterm/commit/45868d95ff43596aa1311484e4c0feb23d01ef9d))

## 0.1.0 (2026-12-04)


### Features

* offer the files only to a tab with a single pane ([#14](https://github.com/Socle/sgkterm/issues/14)) ([48bd22e](https://github.com/Socle/sgkterm/commit/48bd22e117b8a6e8ea6a13e8e3be6766b3a7a0fb))
* SGKterm, an SSH client with Kerberos ([9681052](https://github.com/Socle/sgkterm/commit/96810527dfc682c09a482f3a71ae4469f64e8136))


### Bug Fixes

* **deps:** update gpui to v1.31.0 ([#10](https://github.com/Socle/sgkterm/issues/10)) ([60f9973](https://github.com/Socle/sgkterm/commit/60f997300980d8734dd53844dabf77403961e26a))
* **deps:** update rust crate zbus to v6 ([#11](https://github.com/Socle/sgkterm/issues/11)) ([0c6adad](https://github.com/Socle/sgkterm/commit/0c6adadbf08bdf137a2003a0bd5676cddcf82dd8))
* try another port when the free one given is taken on the second loopback ([#6](https://github.com/Socle/sgkterm/issues/6)) ([5550c77](https://github.com/Socle/sgkterm/commit/5550c77f3b792c22dcc1633ab1cec28986179991))
