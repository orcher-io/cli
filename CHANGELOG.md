# Changelog

## [0.2.5](https://github.com/orcher-io/cli/compare/v0.2.4...v0.2.5) (2027-01-02)


### Bug Fixes

* start engine 0.8.1 by default ([#95](https://github.com/orcher-io/cli/issues/95)) ([569bd85](https://github.com/orcher-io/cli/commit/569bd859d9a037947e6a5a4e469f3859f5a14990))
* update zbus for a deadlock advisory ([#98](https://github.com/orcher-io/cli/issues/98)) ([2c727e7](https://github.com/orcher-io/cli/commit/2c727e7a6393207c509a0fff2cd5061b63591881))

## [0.2.4](https://github.com/orcher-io/cli/compare/v0.2.3...v0.2.4) (2026-12-31)


### Bug Fixes

* start engine 0.8.0 by default ([#91](https://github.com/orcher-io/cli/issues/91)) ([9074565](https://github.com/orcher-io/cli/commit/907456563c5438f09124085618119e07b223a06a))
* use the current engine and SDK versions ([#92](https://github.com/orcher-io/cli/issues/92)) ([67ff0cf](https://github.com/orcher-io/cli/commit/67ff0cf80e747cc18645d4df7824561998721f58))

## [0.2.3](https://github.com/orcher-io/cli/compare/v0.2.2...v0.2.3) (2026-12-30)


### Features

* read the engine address from ORCHER_SERVER_URL ([#88](https://github.com/orcher-io/cli/issues/88)) ([8355a08](https://github.com/orcher-io/cli/commit/8355a0849fd0535bb69f223f34ccaa78c40c951b))


### Bug Fixes

* clear three advisories from the dependencies ([#89](https://github.com/orcher-io/cli/issues/89)) ([eae7875](https://github.com/orcher-io/cli/commit/eae78759b8a31e8d20387550734a9c7cecda5310))
* use the current engine and SDK versions ([#86](https://github.com/orcher-io/cli/issues/86)) ([58a8ca8](https://github.com/orcher-io/cli/commit/58a8ca842f740d1852ae8070bce3f73003d51968))

## [0.2.2](https://github.com/orcher-io/cli/compare/v0.2.1...v0.2.2) (2026-12-29)


### Features

* **namespace:** set and unset single settings with --set and --unset ([#72](https://github.com/orcher-io/cli/issues/72)) ([ba183cb](https://github.com/orcher-io/cli/commit/ba183cb110fa3cf62569ea1bdf5a610619aa0e3d))


### Bug Fixes

* act on the context the command names ([#77](https://github.com/orcher-io/cli/issues/77)) ([be6fd74](https://github.com/orcher-io/cli/commit/be6fd74f2420bbf0fb205cc15586a72e23e1e658))
* **auth:** delete every stored item on logout ([#84](https://github.com/orcher-io/cli/issues/84)) ([f9514b2](https://github.com/orcher-io/cli/commit/f9514b269099a25f1cd1a1e2a5f3cac1fd6453fd))
* start new projects on the SDKs that keep every event ([#85](https://github.com/orcher-io/cli/issues/85)) ([2aaad72](https://github.com/orcher-io/cli/commit/2aaad726275addd4567e7dec46fb6c845b5b3b0b))
* use a keychain library without the zbus advisory ([#83](https://github.com/orcher-io/cli/issues/83)) ([5bc34aa](https://github.com/orcher-io/cli/commit/5bc34aa3a7a2fc26ef0989cd3bfacc7d6443f35f))
* use the current engine and SDK versions ([#81](https://github.com/orcher-io/cli/issues/81)) ([82e581b](https://github.com/orcher-io/cli/commit/82e581bb0c0dc1b0ba7736169694d883b51cbf28))
* use the current engine and SDK versions ([#82](https://github.com/orcher-io/cli/issues/82)) ([553035c](https://github.com/orcher-io/cli/commit/553035c0d096081c3a3d78bf862206337c684e61))
* **workflow:** name exported runs by the caller's workflow id ([#73](https://github.com/orcher-io/cli/issues/73)) ([9832b51](https://github.com/orcher-io/cli/commit/9832b5159e65d99fc954f7d5081a657a3d817fb5))


### Documentation

* link the Discord server ([#75](https://github.com/orcher-io/cli/issues/75)) ([11db198](https://github.com/orcher-io/cli/commit/11db1988786d4386c65512713d38e2ca8139bcab))

## [0.2.1](https://github.com/orcher-io/cli/compare/v0.2.0...v0.2.1) (2026-12-25)


### Bug Fixes

* **namespace:** send a retention period only when one is given ([#69](https://github.com/orcher-io/cli/issues/69)) ([aed3df5](https://github.com/orcher-io/cli/commit/aed3df5d2c8d9aa91764c7c130ed5b12077995a4))

## [0.2.0](https://github.com/orcher-io/cli/compare/v0.1.8...v0.2.0) (2026-12-25)


### ⚠ BREAKING CHANGES

* keep credentials off unencrypted connections ([#63](https://github.com/orcher-io/cli/issues/63))

### Features

* show and set how open runs move to a queue's current release ([#60](https://github.com/orcher-io/cli/issues/60)) ([c5bbbca](https://github.com/orcher-io/cli/commit/c5bbbcaecca6ced78884d8c7d9a8846f98b24f46))


### Bug Fixes

* keep credentials off unencrypted connections ([#63](https://github.com/orcher-io/cli/issues/63)) ([4ba9eea](https://github.com/orcher-io/cli/commit/4ba9eead57d1b21d0e353fb85e903d234a65336e))
* **logs:** print a workflow's last lines when following it to its end ([#66](https://github.com/orcher-io/cli/issues/66)) ([fe89b67](https://github.com/orcher-io/cli/commit/fe89b67267ca9b292605a9a61aad31d59eda84f8))


### Documentation

* **cli:** say what the local engine's HTTP port serves ([#67](https://github.com/orcher-io/cli/issues/67)) ([f88fa88](https://github.com/orcher-io/cli/commit/f88fa88f8ef7a2f19491ae8cd07d0c3d3cc6ee37))

## [0.1.8](https://github.com/orcher-io/cli/compare/v0.1.7...v0.1.8) (2026-12-20)


### Features

* export open runs for replay tests with orcher workflow export ([#55](https://github.com/orcher-io/cli/issues/55)) ([ae4cb3b](https://github.com/orcher-io/cli/commit/ae4cb3bc676e1926c474a5d61965d66c71cc7520))
* show a run that workers refuse as blocked ([#58](https://github.com/orcher-io/cli/issues/58)) ([96b03f1](https://github.com/orcher-io/cli/commit/96b03f1e59bc530b41af384f7c89eabe4f55372c))

## [0.1.7](https://github.com/orcher-io/cli/compare/v0.1.6...v0.1.7) (2026-12-14)


### Bug Fixes

* **auth:** show auth again, with API-key login only ([#53](https://github.com/orcher-io/cli/issues/53)) ([0eebc0a](https://github.com/orcher-io/cli/commit/0eebc0aeefa3b22fb93959acc8764e65366458db)), closes [#52](https://github.com/orcher-io/cli/issues/52)
* **dev:** name ORCHER_URL too when the engine is on another port ([#50](https://github.com/orcher-io/cli/issues/50)) ([d503657](https://github.com/orcher-io/cli/commit/d50365711634763063dc7f3b0e5b9d0a485fb889)), closes [#48](https://github.com/orcher-io/cli/issues/48)
* **server:** say which database server start uses and where it came from ([#40](https://github.com/orcher-io/cli/issues/40)) ([f788835](https://github.com/orcher-io/cli/commit/f78883501f2187bc903138114e0e2e7608596acf)), closes [#33](https://github.com/orcher-io/cli/issues/33)
* stop advertising ORCHER Cloud, which is not available yet ([#49](https://github.com/orcher-io/cli/issues/49)) ([6679015](https://github.com/orcher-io/cli/commit/667901519e908adaa8412a8aeda4007cfa9d2ea0)), closes [#47](https://github.com/orcher-io/cli/issues/47)

## [0.1.6](https://github.com/orcher-io/cli/compare/v0.1.5...v0.1.6) (2026-11-28)


### Features

* **new:** a new project says Hello, world! ([#36](https://github.com/orcher-io/cli/issues/36)) ([4253d93](https://github.com/orcher-io/cli/commit/4253d935b071be2055f5d71bcb16f91fc1815ee9))

## [0.1.5](https://github.com/orcher-io/cli/compare/v0.1.4...v0.1.5) (2026-11-24)


### Features

* run engine 0.7.0 by default, and say it is Apache-2.0 ([#27](https://github.com/orcher-io/cli/issues/27)) ([c9f12ef](https://github.com/orcher-io/cli/commit/c9f12ef4783e2667c296a6d5a2292ddf99319a09))


### Bug Fixes

* **new:** generate projects on the current SDK releases ([#34](https://github.com/orcher-io/cli/issues/34)) ([cd715aa](https://github.com/orcher-io/cli/commit/cd715aa556c3cb58c5b94716c0030f4bddd800fd)), closes [#31](https://github.com/orcher-io/cli/issues/31)


### Documentation

* link the documentation site from the README ([#30](https://github.com/orcher-io/cli/issues/30)) ([ac77815](https://github.com/orcher-io/cli/commit/ac778151c748a1641f357debd80a2f95eafef257))

## [0.1.4](https://github.com/orcher-io/cli/compare/v0.1.3...v0.1.4) (2026-11-11)


### Bug Fixes

* **release:** build Apple silicon on macos-15 ([#25](https://github.com/orcher-io/cli/issues/25)) ([567bf1d](https://github.com/orcher-io/cli/commit/567bf1d8bb9441789f7c6784314bf1468425ee1c))

## [0.1.3](https://github.com/orcher-io/cli/compare/v0.1.2...v0.1.3) (2026-11-10)


### Features

* **dev:** show the engine's dashboard, open it, or turn it off ([#23](https://github.com/orcher-io/cli/issues/23)) ([ce273ec](https://github.com/orcher-io/cli/commit/ce273ec7cdc9612a19a1556c6004ec74ebf249b0))

## [0.1.2](https://github.com/orcher-io/cli/compare/v0.1.1...v0.1.2) (2026-10-26)


### Features

* let the local engine run without authentication when it is published on loopback ([#19](https://github.com/orcher-io/cli/issues/19)) ([1b0a549](https://github.com/orcher-io/cli/commit/1b0a549e64885fd41643061e460b03308bc40bbf))
* manage the engine's API keys with orcher api-key ([#21](https://github.com/orcher-io/cli/issues/21)) ([56df437](https://github.com/orcher-io/cli/commit/56df43784ae6f76d0270c89a603e5562b428f429))

## [0.1.1](https://github.com/orcher-io/cli/compare/v0.1.0...v0.1.1) (2026-10-04)


### Bug Fixes

* show the README banner on the package registries ([#17](https://github.com/orcher-io/cli/issues/17)) ([d4fe274](https://github.com/orcher-io/cli/commit/d4fe2744b0c5078ccfb30d33d1b0ddc459af62df))

## 0.1.0 (2026-10-04)


### ⚠ BREAKING CHANGES

* port the full CLI from the engine repository ([#4](https://github.com/orcher-io/cli/issues/4))

### Features

* generate Python, TypeScript and Rust projects on the published SDKs ([#6](https://github.com/orcher-io/cli/issues/6)) ([c9413ca](https://github.com/orcher-io/cli/commit/c9413cad2959e91aea304139a37a976252edd449))
* run a local engine in Docker with orcher dev ([#1](https://github.com/orcher-io/cli/issues/1)) ([f67ae0d](https://github.com/orcher-io/cli/commit/f67ae0d06855612f3f3ffc9af8e38652173af739))
* start workflows and wait for their results ([#2](https://github.com/orcher-io/cli/issues/2)) ([b8b2e1e](https://github.com/orcher-io/cli/commit/b8b2e1e9855c2da344ada57b13924c4a40fa2cc5))
* the ORCHER command-line interface ([f3c0c93](https://github.com/orcher-io/cli/commit/f3c0c9354e584846557401a072acb0c48acaaf12))


### Bug Fixes

* build on Windows, and check it in CI ([#12](https://github.com/orcher-io/cli/issues/12)) ([e09520c](https://github.com/orcher-io/cli/commit/e09520cf5fddd36f32ee1fd95d559bc243e9a0b9))
* filter queue list and stats by task queue on the client ([#5](https://github.com/orcher-io/cli/issues/5)) ([cf53d53](https://github.com/orcher-io/cli/commit/cf53d5349f795d6bea5fb569071d67a2ad56d941))
* speak the cloud gateway's auth API and keep logins without a keychain ([#8](https://github.com/orcher-io/cli/issues/8)) ([e2262be](https://github.com/orcher-io/cli/commit/e2262be6b3391e0c3dd930a51fe9883362f385fb))


### Changes

* port the full CLI from the engine repository ([#4](https://github.com/orcher-io/cli/issues/4)) ([fc2df46](https://github.com/orcher-io/cli/commit/fc2df4698833a1dfe7acaef2981199f5613c7bc8))


### Documentation

* say what the remaining stubs do instead of what they might become ([#9](https://github.com/orcher-io/cli/issues/9)) ([b0398a3](https://github.com/orcher-io/cli/commit/b0398a3da900ff0a6cbd0b6c335a6fcbf3257253))
