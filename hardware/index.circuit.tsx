import { FAB_RULES, POUR_CLEARANCE_MM } from "./src/fab-rules"
import {
  ANTENNA_CUTOUT,
  ANTENNA_KEEPOUT_LEFT,
  ANTENNA_KEEPOUT_RIGHT,
  BOARD_HEIGHT_MM,
  BOARD_WIDTH_MM,
} from "./src/placement"
import { Display } from "./src/sections/Display"
import { Mcu } from "./src/sections/Mcu"
import { Motion } from "./src/sections/Motion"
import { Power } from "./src/sections/Power"
import { Sensors } from "./src/sections/Sensors"
import { Storage } from "./src/sections/Storage"
import { Voice } from "./src/sections/Voice"


/** baro main board: ESP32-S3 environmental monitor main board. */
export default () => (
  <board width={`${BOARD_WIDTH_MM}mm`} height={`${BOARD_HEIGHT_MM}mm`} layers={2} {...FAB_RULES}>
    <net name="GND" isGroundNet />
    <net name="V3V3" isPowerNet />
    <net name="VBUS" isPowerNet />
    <net name="VSYS" isPowerNet />
    <net name="VBAT" isPowerNet />
    <cutout shape="rect" {...ANTENNA_CUTOUT} />
    <keepout shape="rect" layers={["top", "bottom"]} {...ANTENNA_KEEPOUT_LEFT} />
    <keepout shape="rect" layers={["top", "bottom"]} {...ANTENNA_KEEPOUT_RIGHT} />
    <copperpour connectsTo="net.GND" layer="top" boardEdgeMargin={FAB_RULES.minBoardEdgeClearance} cutoutMargin={FAB_RULES.minBoardEdgeClearance} clearance={POUR_CLEARANCE_MM} />
    <copperpour connectsTo="net.GND" layer="bottom" boardEdgeMargin={FAB_RULES.minBoardEdgeClearance} cutoutMargin={FAB_RULES.minBoardEdgeClearance} clearance={POUR_CLEARANCE_MM} />
    <Power />
    <Mcu />
    <Sensors />
    <Motion />
    <Voice />
    <Display />
    <Storage />
  </board>
)
