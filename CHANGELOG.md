# Changelog

All notable changes to **ThinkPro Vantage** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) (while pre-1.0, breaking changes and new features bump the minor version).

## [Unreleased]

## [0.5.0] - 2026-12-11

### Highlights & Capabilities

- New Tauri commands: `updater::auto_resolve_configs`, `updater::check_for_updates`, `updater::install_app_update`, `updater::remove_local_shadow_binary`

### Features

- add in-app auto-update, config auto-resolve with warnings, and multi-distro upgrade ([a663eec](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/a663eec47077c60710aeb6b4268d2f5b2cfe4768))

**Full Changelog:** [v0.4.0...v0.5.0](https://github.com/ArkhiMuttaqina/thinkpro-vantage/compare/v0.4.0...v0.5.0)

## [0.4.0] - 2026-12-11

### Highlights & Capabilities

- New MCP tools (15): `diagnose_power_management`, `get_clock_limits`, `get_fan_curve`, `get_gpu_info`, `get_power_profile`, `get_security_status`, `get_system_monitor`, `get_system_overview`, `get_tlp_settings`, `preview_tlp_changes`, `set_cpu_governor`, `set_fan_curve`, `set_gpu_clock_limit`, `set_power_profile`, `set_turbo_boost`
- New Tauri commands: `power::writer::power_migrate_dropin`

### Features

- **docs:** rotating OS install showcase; drop revamp plan ([7613e5b](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/7613e5b6e9beaa9bff15b7ec5450e6e06bc17570))
- **docs:** animated landing page revamp ([ddf7afd](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/ddf7afd78e837d895e10174c7e9830cfe3ec19d5))

### Bug Fixes

- **readme:** repair the docs badge (shields.io 404) ([45e1c7f](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/45e1c7f7d8d257572e3cdd964734441d251896d3))
- **docs:** correct copyright, tray logo, install commands, and serve the apt repo ([8b70bbe](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/8b70bbe9f645a3b662a4dc5bf4c9424f82cca5bc))
- **docs:** base path for the GitHub Pages project site ([c101a82](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/c101a82e83a4236ef28871c60c9c441f7fb9ba77))

### Security & Maintenance

- Update documentation link in README.md ([98eb460](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/98eb460ae5c6f220aab36dd81486a5b3b3f0564f))

**Full Changelog:** [v0.3.0...v0.4.0](https://github.com/ArkhiMuttaqina/thinkpro-vantage/compare/v0.3.0...v0.4.0)

## [0.3.0] - 2026-11-12

### Highlights & Capabilities

- New Tauri commands: `autostart::get_autostart_status`, `autostart::set_autostart`, `overview::get_device_serial`, `overview::get_memory_speed`, `overview::get_package_watts`, `overview::get_storage_health`, `overview::get_system_overview`, `performance::clear_gpu_clock_cap`, `performance::get_clock_limits`, `performance::reattach_gpu`, `performance::set_gpu_clock_level`, `power::arbiter::power_owners`, `power::doctor::power_doctor`, `power::tlp::tlp_config`, `power::tlp::tlp_schema`, `power::writer::power_apply_changes`, `power::writer::power_preview_changes`, `power::writer::power_rollback_dropin`, `terminal::open_terminal_with`
- New UI views: `power`

### Features

- Linux-only build, tray logo in sidebar, recommended setup docs ([37e274a](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/37e274a49c8d18138bd594187fbcfc0ccf3bb8de))
- rebrand logos and carry in-flight power/battery/LACT work ([466093a](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/466093a59f703992d40976b44041093dc2f9a32e))
- Detect the distribution properly, and let a remedy open a terminal ([3a48d09](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/3a48d09bbde681fe6e9829fd91a390bdb7e3c344))

### Bug Fixes

- **docs:** sync screenshots into docs/public so vitepress resolves them ([7143b9c](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/7143b9cd04136b810ab9438e04c85e2288ee52d4))
- **security:** upgrade rmcp to 3 and rustls-webpki to clear cargo audit ([4cfe526](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/4cfe526c941a551c5f13ac9bd8553d9558a9974b))
- **install:** kill the running instance by path, not comm name ([4f1897d](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/4f1897d39153ca972672b7475ba9159d1a0e1f71))

### Documentation

- add release SOP, AGENTS.md, and PROJECT.md ([3852e65](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/3852e65d66c92d3b70d589acc0b0ce2ae2baa38b))
- Document the shell extension and fix the AppImage asset name ([c85fe04](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/c85fe0419ce9a8a4510719b6ec68367951e8b0e7))

### Security & Maintenance

- **deps:** clear the chaseable cargo audit warnings ([11c2060](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/11c206013b68896d361c8c846b8dfc2508f2b8ff))
- Show what the app has written, and document both new pages ([25c003b](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/25c003b656cbd3a6b00a1b1f280a5368a5e4a740))
- Write TLP settings in one file the app can delete, and read binary memory units ([16a9dbc](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/16a9dbc3a83f830dd73f3b2ada89aeed277ca9f3))
- Diagnose power management instead of guessing at it ([b7090c6](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/b7090c65d18893097c1db1a5a500bf1612d110e7))
- Read the GPU the way this hardware actually reports it ([b4cbbff](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/b4cbbffe5d227e75497da46e8427bac26685c393))
- Lay the overview cards out two-up ([a605c19](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/a605c19fdac42a676604bdc7f143e7208b5e823a))
- Rebuild Home as a machine overview, and give the module-parameter fix a button ([49a0492](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/49a04923febfaf88328b1877d71d19e9dc0f0588))
- Name one main category in the desktop entry ([f2e5667](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/f2e56679aafd9d82fc170b35ac150018a54aaee2))
- Advertise the shell versions the extension is actually loadable on ([a1f0bb2](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/a1f0bb2fac937a7ed1929f339634f2de6e35baee))
- Carry the real author address through the publishing metadata ([860640d](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/860640dce606eb66a74da3d89a6051e460ce9e2c))
- Read TLP's own files to build the power editor schema ([73b2b35](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/73b2b3515acdbb7041ff5ac812a3bdc9177dedef))
- Point package metadata and docs at the fork, and record the verification path ([2315c5e](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/2315c5e6b3e01d5400a2453a900a4ec47d49f919))
- Report power ownership, and repair paths the rename corrupted ([48decb3](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/48decb32e7195918105f49ec64d52c27e75fdce1))
- Apply the repo lint and format fixes to the new shell files ([67ae1ae](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/67ae1ae8bac760160e6ad435f2b18b8934cfdd5c))
- Satisfy the repo lint and format gates for the new shell ([94ce6a8](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/94ce6a89131b46300f8447213bc95cbbafd1f2fe))
- Rebrand to ThinkPro Vantage and build the design-token shell ([552b4cd](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/552b4cdcdcd17ad6e1c5b857ddb53e8269d8ff53))

**Full Changelog:** [v0.2.0-baseline...v0.3.0](https://github.com/ArkhiMuttaqina/thinkpro-vantage/compare/v0.2.0-baseline...v0.3.0)

## [0.2.0-baseline] - 2026-11-03

### Security & Maintenance

- thinkutils 0.2.0 as imported (pre-revamp) ([2ba1a55](https://github.com/ArkhiMuttaqina/thinkpro-vantage/commit/2ba1a557dfdce54d716c743ec678c3c0ce7c2616))
