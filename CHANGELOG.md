# Changelog

## 0.1.0 (2026-12-06)


### Features

* add a voice with a MAX98357A amplifier ([#17](https://github.com/trevorflahardy/baro-rs/issues/17)) ([6e1fd00](https://github.com/trevorflahardy/baro-rs/commit/6e1fd00222da3b9e8c21732218a093fda6edd961))
* add BMP388 barometric pressure sensor ([#9](https://github.com/trevorflahardy/baro-rs/issues/9)) ([c73fce6](https://github.com/trevorflahardy/baro-rs/commit/c73fce60be9149e35af61c988399f995149f5043))
* add bring-up diagnostics for first hardware boot ([#104](https://github.com/trevorflahardy/baro-rs/issues/104)) ([6f8c22e](https://github.com/trevorflahardy/baro-rs/commit/6f8c22eed73c4cbe6ffb9a7c75b4bc00ed5a0932))
* **firmware:** add the Waveshare AMOLED 1.43 board and drop the CoreS3 ([#16](https://github.com/trevorflahardy/baro-rs/issues/16)) ([2b374cf](https://github.com/trevorflahardy/baro-rs/commit/2b374cf03de067edec52c552f74d43ad6954beee))
* **firmware:** log an I2C bus scan at boot ([#95](https://github.com/trevorflahardy/baro-rs/issues/95)) ([7836307](https://github.com/trevorflahardy/baro-rs/commit/78363072d70f9d8da80427ad5a2f78d18fdc64b4))
* **hardware:** add IMU and voice amplifier, reserve the AMOLED pins ([#18](https://github.com/trevorflahardy/baro-rs/issues/18)) ([86ab286](https://github.com/trevorflahardy/baro-rs/commit/86ab286ea41586d8a6730cd9c5d5fd04d79553cb))
* **hardware:** rev A main board as tscircuit code with CI ([#12](https://github.com/trevorflahardy/baro-rs/issues/12)) ([4285d81](https://github.com/trevorflahardy/baro-rs/commit/4285d81f112d3ce4a0cc8fcdde5757f8d5001d3a))
* implement touch debounce logic to improve touch interaction handling ([21d45ee](https://github.com/trevorflahardy/baro-rs/commit/21d45ee6027cb1fe5c9cae4657a7169e1c36abeb))
* sync firmware, core and simulator with the rev A board ([#13](https://github.com/trevorflahardy/baro-rs/issues/13)) ([2cec4ce](https://github.com/trevorflahardy/baro-rs/commit/2cec4cefd49fc0d2bceb5102f4abf93eff076975))
* **ui:** redesign every page for the 466 px round AMOLED ([#97](https://github.com/trevorflahardy/baro-rs/issues/97)) ([aa56360](https://github.com/trevorflahardy/baro-rs/commit/aa5636084662b46a358cd170acc1dbc4f43201c3))


### Bug Fixes

* show a missing sensor as missing, not 0 ([#96](https://github.com/trevorflahardy/baro-rs/issues/96)) ([8b0208a](https://github.com/trevorflahardy/baro-rs/commit/8b0208a8fd4998fd2e98dc4cc4d3aa45090a628e))
