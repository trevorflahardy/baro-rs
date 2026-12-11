# Changelog

## 0.1.0 (2026-12-11)


### Features

* add a voice with a MAX98357A amplifier ([#17](https://github.com/trevorflahardy/baro-rs/issues/17)) ([6e1fd00](https://github.com/trevorflahardy/baro-rs/commit/6e1fd00222da3b9e8c21732218a093fda6edd961))
* add BMP388 barometric pressure sensor ([#9](https://github.com/trevorflahardy/baro-rs/issues/9)) ([c73fce6](https://github.com/trevorflahardy/baro-rs/commit/c73fce60be9149e35af61c988399f995149f5043))
* add bring-up diagnostics for first hardware boot ([#104](https://github.com/trevorflahardy/baro-rs/issues/104)) ([6f8c22e](https://github.com/trevorflahardy/baro-rs/commit/6f8c22eed73c4cbe6ffb9a7c75b4bc00ed5a0932))
* brightness setting on the Display page ([#121](https://github.com/trevorflahardy/baro-rs/issues/121)) ([e88bd98](https://github.com/trevorflahardy/baro-rs/commit/e88bd9881c5a9af954bb86862553af40f8093731))
* drive a running device over the debug probe ([#113](https://github.com/trevorflahardy/baro-rs/issues/113)) ([da663a9](https://github.com/trevorflahardy/baro-rs/commit/da663a96f5eb458e644df300f06177e6231248d5))
* **firmware:** add the Waveshare AMOLED 1.43 board and drop the CoreS3 ([#16](https://github.com/trevorflahardy/baro-rs/issues/16)) ([2b374cf](https://github.com/trevorflahardy/baro-rs/commit/2b374cf03de067edec52c552f74d43ad6954beee))
* **firmware:** log an I2C bus scan at boot ([#95](https://github.com/trevorflahardy/baro-rs/issues/95)) ([7836307](https://github.com/trevorflahardy/baro-rs/commit/78363072d70f9d8da80427ad5a2f78d18fdc64b4))
* flash, benchmark and profile rendering from make ([#142](https://github.com/trevorflahardy/baro-rs/issues/142)) ([db05c67](https://github.com/trevorflahardy/baro-rs/commit/db05c67cdeade8146bf87feeb334f9443fd078fc))
* **hardware:** add IMU and voice amplifier, reserve the AMOLED pins ([#18](https://github.com/trevorflahardy/baro-rs/issues/18)) ([86ab286](https://github.com/trevorflahardy/baro-rs/commit/86ab286ea41586d8a6730cd9c5d5fd04d79553cb))
* **hardware:** rev A main board as tscircuit code with CI ([#12](https://github.com/trevorflahardy/baro-rs/issues/12)) ([4285d81](https://github.com/trevorflahardy/baro-rs/commit/4285d81f112d3ce4a0cc8fcdde5757f8d5001d3a))
* implement touch debounce logic to improve touch interaction handling ([21d45ee](https://github.com/trevorflahardy/baro-rs/commit/21d45ee6027cb1fe5c9cae4657a7169e1c36abeb))
* join Wi-Fi from the settings on the device ([#137](https://github.com/trevorflahardy/baro-rs/issues/137)) ([fb44c44](https://github.com/trevorflahardy/baro-rs/commit/fb44c44dacce07fd7b1e1580b6e576d3da69bc6f)), closes [#86](https://github.com/trevorflahardy/baro-rs/issues/86)
* keep settings on the SD card across a reboot ([#125](https://github.com/trevorflahardy/baro-rs/issues/125)) ([269face](https://github.com/trevorflahardy/baro-rs/commit/269faceb7c75fec0f5fdb4c3b1062a6999bef467))
* make a running device panic on purpose over the debug probe ([#117](https://github.com/trevorflahardy/baro-rs/issues/117)) ([3d3a8b9](https://github.com/trevorflahardy/baro-rs/commit/3d3a8b9346bad6a55c8de43170880f17b03a235c))
* print the readings stored on a device's SD card ([#123](https://github.com/trevorflahardy/baro-rs/issues/123)) ([2ad800c](https://github.com/trevorflahardy/baro-rs/commit/2ad800c02b508823ca52ac7d9fc50cecaa203aa5))
* read each sensor on its own schedule ([#144](https://github.com/trevorflahardy/baro-rs/issues/144)) ([c18e38f](https://github.com/trevorflahardy/baro-rs/commit/c18e38f7c4b3cacd9b9c06101674d75e0e039564))
* read logs and screenshots off a running device ([#111](https://github.com/trevorflahardy/baro-rs/issues/111)) ([fe17f79](https://github.com/trevorflahardy/baro-rs/commit/fe17f79deda8d30a62e029c01ad09e36ae027a6e))
* read the SD card of a running device over the debug probe ([#122](https://github.com/trevorflahardy/baro-rs/issues/122)) ([a910c3e](https://github.com/trevorflahardy/baro-rs/commit/a910c3e9b8cf50dfa6930bc857494c76232d6f00))
* show live motion readings on the diagnostics page ([#131](https://github.com/trevorflahardy/baro-rs/issues/131)) ([7f37f7f](https://github.com/trevorflahardy/baro-rs/commit/7f37f7f435db8c0122ac94fa70e08066ec5ff84b))
* sync firmware, core and simulator with the rev A board ([#13](https://github.com/trevorflahardy/baro-rs/issues/13)) ([2cec4ce](https://github.com/trevorflahardy/baro-rs/commit/2cec4cefd49fc0d2bceb5102f4abf93eff076975))
* **ui:** redesign every page for the 466 px round AMOLED ([#97](https://github.com/trevorflahardy/baro-rs/issues/97)) ([aa56360](https://github.com/trevorflahardy/baro-rs/commit/aa5636084662b46a358cd170acc1dbc4f43201c3))


### Bug Fixes

* boot on hardware and paint the whole first frame ([#108](https://github.com/trevorflahardy/baro-rs/issues/108)) ([9f27eb5](https://github.com/trevorflahardy/baro-rs/commit/9f27eb5dd71cb502b2f54c0a1a1e2033e01153ff))
* give the firmware a second internal heap ([#119](https://github.com/trevorflahardy/baro-rs/issues/119)) ([a0c9bb7](https://github.com/trevorflahardy/baro-rs/commit/a0c9bb719fe90f1906ab4e2e1d1e4e7937ff4617))
* judge light for a home, so a lit or dark room is not poor ([#128](https://github.com/trevorflahardy/baro-rs/issues/128)) ([9397dc2](https://github.com/trevorflahardy/baro-rs/commit/9397dc227e9ee8cfac709d3cdd467583fa34995c))
* keep sensor reads on time while the SD card is written ([#145](https://github.com/trevorflahardy/baro-rs/issues/145)) ([9d0f9f5](https://github.com/trevorflahardy/baro-rs/commit/9d0f9f50f7b81ae718ed3972f393e92a53280115))
* read and show sensors when the time is unknown ([#120](https://github.com/trevorflahardy/baro-rs/issues/120)) ([ed9f5a4](https://github.com/trevorflahardy/baro-rs/commit/ed9f5a4517ebc55f1843052da9efffd300fae16c))
* redraw a page only when it is dirty ([#118](https://github.com/trevorflahardy/baro-rs/issues/118)) ([0eee9e0](https://github.com/trevorflahardy/baro-rs/commit/0eee9e02155eeca7ce777d6161a2ad2620a7075a))
* sensor reads that never finish no longer stop the sensor task ([#126](https://github.com/trevorflahardy/baro-rs/issues/126)) ([b1def27](https://github.com/trevorflahardy/baro-rs/commit/b1def27adb2cbd84d943c5c8b6623392fea77a75))
* **sensors:** store CO2 in milli-ppm like every other reading ([#112](https://github.com/trevorflahardy/baro-rs/issues/112)) ([f1f95da](https://github.com/trevorflahardy/baro-rs/commit/f1f95dac08e48397d1fd11819352a35f1d277cb1))
* show a missing sensor as missing, not 0 ([#96](https://github.com/trevorflahardy/baro-rs/issues/96)) ([8b0208a](https://github.com/trevorflahardy/baro-rs/commit/8b0208a8fd4998fd2e98dc4cc4d3aa45090a628e))


### Performance Improvements

* draw and send frames several times faster ([#140](https://github.com/trevorflahardy/baro-rs/issues/140)) ([3042b15](https://github.com/trevorflahardy/baro-rs/commit/3042b156259cd6ffd298e204b7805b6b1b76944a))
* run the display manager on the second core ([#141](https://github.com/trevorflahardy/baro-rs/issues/141)) ([20b9845](https://github.com/trevorflahardy/baro-rs/commit/20b98456eb4d3b597db25071b8bda9a4bb4ac5d4))
