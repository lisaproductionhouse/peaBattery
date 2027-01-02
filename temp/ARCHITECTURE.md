# Kiến trúc peaBattery

## 0. Phạm vi

peaBattery **không dùng để sạc**. Mục đích: đọc số đo của pack Li-ion và chuyển mức bảo mật
(Sealed → Unsealed → Full Access) của đồng hồ pin (gas gauge), qua một board cầu nối thay được. Chip đầu
tiên: TI BQ40Z50. (Bộ sạc TI BQ25773 từng được thử ở một bước trước đó; mã cho nó đã gỡ bỏ, nhưng kiến trúc
hai trục — chip và board — vẫn giữ nguyên nên việc đó không ảnh hưởng gì tới phần còn lại.)

## 1. Hai trục độc lập: chip và board

- **Chip**: đồng hồ pin TI (BQ40Z50 trước, các dòng SBS khác sau — xem §3).
- **Board cầu nối**: ít nhất ESP32, CP2112, Arduino Uno; ứng dụng không phụ thuộc cứng vào board nào.

Thêm chip không đụng board, thêm board không đụng chip, và cả hai không đụng UI.

```
 peabattery-app (GPUI)
        │ SessionEvent ▲ / lệnh (AccessMode, SecurityCommand) ▼
 peabattery-core: session ── dyn Chip ◄── Registry<ChipSpec>        (trục chip)
                              │
              ┌───────────────┴────────────────┐
   peabattery-adapters (SmartBattery chuẩn)   peabattery-chip-bq40z50 (BQ40Z50 thật)
   peabattery-sim (mô phỏng, cả hai mức)        │
                              ▼ BusHandle: embedded-hal(-async) I2c
                  I2cTransport + TransportCaps ◄── BackendRegistry  (trục board)
                   │                    │
     peabattery-link (giao thức chung)  backend CP2112 (chưa viết, chỗ cắm đã có)
     ESP32-C3 · Arduino Uno · RP2040...
```

## 2. Mô hình số đo

`Telemetry` ôm `readings: GaugeReadings` (điện áp pack, dòng, SOC, SOH, dung lượng, chu kỳ, thời gian còn
lại, điện áp từng cell), `temperatures`, `flags` (cờ của chip), `notices` (vì sao một số đo vắng mặt), và
`security: Option<SecurityState>` — mức bảo mật đọc **miễn phí** cùng telemetry thường (TI gói nó trong
`OperationStatus`), không cần lệnh riêng chỉ để xem.

## 3. Trục chip

- `Chip`: `descriptor` · `identify` · `poll` (không bao giờ ghi) · `security_control` (tuỳ chọn).
- `SecurityControl`: `security_state` · `send_access_key([u16;2])` · `seal()`. Khoá sai **không** báo lỗi bus —
  chỉ không đổi mức; gọi lại `security_state()` sau mỗi lệnh là cách duy nhất biết có tác dụng hay không.
- `AccessMode`: `ObserveOnly` (mặc định, chỉ đọc) hoặc `Control` (cho phép lệnh bảo mật). Session kiểm tra qua
  `control::authorize` trước khi chạm vào `SecurityControl` — chốt ghi duy nhất.
- `ChipSpec` = mô tả tĩnh + cách gắn (`Virtual` | `I2c { default_address }`) + hàm mở; đăng ký vào `Registry`.
- `Capability` quyết định UI bật/tắt gì (`SecurityModes`, `Registers`, `DataFlash`...).

### Hai tầng dùng chung

- **`peabattery-adapters`**: lớp chung trên trait chuẩn `embedded_batteries_async::smart_battery::SmartBattery`.
  `SmartBatteryChip<B>` cho ngay identify/poll cơ bản (điện áp pack, dòng, SOC, chuỗi nhận dạng, cờ
  `BatteryStatus`) với **bất kỳ** driver nào cài trait này — không cần biết chip cụ thể.
- **`peabattery-chip-bq40z50`**: adapter thật, *bọc thêm* lên trên `SmartBatteryChip` (gọi `base.poll()` rồi bổ
  sung) những gì SBS chuẩn không có: điện áp từng cell (`CellVoltage1..4`), ba thanh ghi trạng thái mở rộng
  của TI (`SafetyStatus` 0x51, `PfStatus` 0x53, `OperationStatus` 0x54 — cũng là nơi lấy `SEC`/mức bảo mật),
  và bề mặt `SecurityControl` qua `unseal_fg`/`seal_fg` của driver.

**Revision chọn lúc build, không phải lúc chạy.** `bq40z50-rx` sinh một kiểu Rust khác nhau cho mỗi revision
(R1/R3/R4/R5 — Cargo feature `r1`/`r3`/`r4`/`r5` của `peabattery-chip-bq40z50`, mặc định `r5`). `SmartBattery`
của nó có `async fn` nên không `dyn`-an toàn; chọn lúc chạy cần viết tay forwarding cho khoảng 30 phương thức
across 4 kiểu — chưa có phần cứng r1/r3/r4 để xác nhận một bản forwarding như vậy trả đúng dữ liệu, nên
peaBattery chọn cách chắc hơn: build riêng cho revision cần dùng.

**Thêm chip (chip SBS khác hoặc đồng hồ pin hãng khác):** nếu driver cài `SmartBattery` chuẩn, chỉ cần crate
mới gọi `SmartBatteryChip::new` + đăng ký `ChipSpec` — không cần động vào core hay UI. Muốn thêm phần đặc thù
(cell riêng lẻ, bảo mật kiểu khác) thì viết thêm như `peabattery-chip-bq40z50` đã làm.

## 4. Trục board

- `I2cTransport`: một giao dịch I²C nguyên khối + `TransportCaps` (byte ghi/đọc tối đa, repeated start).
- `BusHandle` kiểm giới hạn **trước khi gửi**: vài thư viện (Arduino `Wire`) cắt cụt mà không báo lỗi.
- `Backend`: `enumerate()` → `Endpoint`, `open()` → `BusHandle` + thông tin board; đăng ký vào `BackendRegistry`.
- Quét I²C bằng đọc 1 byte nên chạy được trên mọi board, không cần lệnh riêng trong giao thức.

Hai họ board:

- **Lập trình được** (ESP32, Uno, RP2040...) chạy firmware nói chung một giao thức
  ([BRIDGE_PROTOCOL](BRIDGE_PROTOCOL.md)) → một backend, `peabattery-link::SerialBridgeBackend`.
- **Cầu cố định** (CP2112...) có giao thức riêng cố định trong hãng, không chạy firmware của peaBattery →
  mỗi loại một crate backend riêng, nói thẳng giao thức của hãng đó. `peabattery-cp2112::Cp2112Backend` là ví
  dụ đầu tiên: nói chuyện trực tiếp với CP2112 qua report HID theo *AN495: CP2112 Interface Specification*
  (Silicon Labs) qua `hidapi`, không qua `peabattery-proto`/firmware nào cả.
- **Không dây**: firmware ESP32-C3 từ bản 0.3.0 nói chính giao thức này qua TCP (Wi-Fi) thay vì qua cổng nối
  tiếp — cùng `peabattery-proto`, khác đường truyền. Kế hoạch tích hợp phía app (thêm `TcpLink`/
  `TcpBridgeBackend`, dò mDNS, tách trạng thái mạch/pin...): [WIFI_INTEGRATION_PLAN.md](WIFI_INTEGRATION_PLAN.md).

Vì hai trục độc lập: đổi trọng tâm từ chip này sang chip khác (như lần pivot sang BQ40Z50) không phải sửa gì
ở `peabattery-proto`, `peabattery-link`, hay firmware ESP32-C3 — chỉ ví dụ `bridge_probe` đổi địa chỉ/lệnh dò.
Tương tự, thêm hẳn một *họ* board mới (CP2112) cũng không phải sửa gì ở trục chip (`peabattery-chip-bq40z50`
dùng `BusHandle` của CP2112 y hệt như của cầu nối tiếp, không biết có gì khác).

### CP2112 — những điểm cần đúng

CP2112 chỉ hiểu đúng ba dạng giao dịch I²C — ghi, đọc, hoặc ghi-rồi-đọc với repeated start — khớp vừa vặn với
ba dạng `embedded-hal` tạo ra cho `write`/`read`/`write_read`; dạng khác bị từ chối. Ba giới hạn cố định của
chip (ghi ≤ 61 byte, phần ghi trước khi đọc ≤ 16 byte, đọc ≤ 512 byte) khai qua `TransportCaps` như mọi
backend khác. Repeated start chỉ có từ bản cứng > 1 — `Cp2112Backend::open` đọc báo cáo "Get Version
Information" để biết, không giả định.

Mỗi giao dịch gồm: gửi report yêu cầu → hỏi dồn dập trạng thái (`Transfer Status Request`, tối đa 10 lần, mỗi
lần chờ 50 ms) cho tới khi *Complete* → nếu có phần đọc, xin dần dữ liệu (`Data Read Force Send`, tối đa 61
byte/lần) tới khi đủ. Theo cả driver nhân Linux lẫn driver FreeBSD (hai bên viết độc lập, cùng kết luận),
CP2112 gộp chung "không thiết bị nào ACK" và "bus bị giữ thấp (timeout)" vào **cùng một mã trạng thái** — phần
cứng không phân biệt được hai trường hợp này. Vì vậy quét địa chỉ I²C (`BusHandle::scan`) phải coi
`BusError::Timeout` giống hệt `BusError::Nack` (không có thiết bị, bỏ qua, quét tiếp) chứ không chỉ riêng
`Nack` — đây là chỗ mình sửa lại `scan()` ở core khi thêm CP2112, và nó cũng làm việc quét với cầu nối tiếp
bền hơn (một địa chỉ phản hồi chậm bất thường không còn làm dừng cả lần quét).

Bố cục byte của từng report đối chiếu chéo hai nguồn độc lập — driver `hid-cp2112.c` của nhân Linux và chính
tài liệu *AN495* của Silicon Labs — và có test thuần (`peabattery-cp2112::protocol`, không cần phần cứng) giữ
đúng bố cục đó. Phần còn lại (`bus.rs`, `backend.rs`, gọi `hidapi` thật) mới biên dịch được, **chưa chạy với
CP2112 thật**.

**Lưu ý khi chạy trên Linux:** mặc định `/dev/hidrawN` chỉ `root` đọc/ghi được, nên lần đầu cắm CP2112 vào máy
Linux rất có thể gặp "permission denied" dù mã không có lỗi gì — cần một rule udev (xem README) chứ không phải
sửa gì trong peaBattery.

## 5. UI đọc được chip theo ba cách

`peabattery-app` có công tắc "Mô phỏng | Serial | CP2112". Mô phỏng dùng `peabattery-sim::SimGauge` (có kịch
bản SOC/nhiệt độ và bảo mật, không cần phần cứng). Serial/CP2112 dùng chung một đường: liệt kê thiết bị của
đúng backend đang chọn (`BackendRegistry::enumerate`, lọc theo `Endpoint.backend`), mở (`Backend::open`, chạy
trong luồng session vì có thể chặn vài giây), rồi dựng `Bq40z50Chip` trên `BusHandle` trả về — `connect()`
không cần biết đang nói qua cổng nối tiếp hay CP2112, `BackendRegistry::open` tự định tuyến theo
`Endpoint.backend`. Số cell nhập tay (1–4) vì SBS không tự báo số cell.

Khoá Unseal/Full Access khi dùng phần cứng thật (Serial hoặc CP2112): gõ hex vào ô nhập riêng (tối đa 8 ký tự
= 32-bit, tách thành `[u16;2]` khi gửi) — chip mô phỏng thì vẫn có hai nút khoá demo cho nhanh, vì khoá đó biết
trước. Nút "Niêm phong lại" dùng được với mọi nguồn vì không cần khoá.

## 6. Mô phỏng và kiểm thử

| Tầng | Dùng để |
|---|---|
| `SimGauge` (mức `Chip`) | phát triển UI, test session — có kịch bản SOC/nhiệt độ **và** bảo mật (khoá demo) |
| `Bq40z50Gauge` (mức thanh ghi/lệnh I²C, `peabattery_sim::i2c`) | chạy **driver `bq40z50-rx` thật** không cần mạch |
| Cầu mô phỏng (`serve` + `MemoryLink`) | test giao thức, giới hạn board nhỏ, mất/trễ phản hồi |

`peabattery-chip-bq40z50` test trên `Bq40z50Gauge` (mức thanh ghi) cho cả luồng đọc số đo lẫn luồng bảo mật
đầy đủ (khoá sai → không đổi; khoá đúng → Unsealed → FullAccess; Seal → về Sealed). `peabattery-link` test
driver thật xuyên suốt qua giao thức cầu nối. Chưa kiểm chứng: cửa sổ GPUI thật (chỉ biên dịch + clippy), phần
cứng thật, firmware ESP32-C3.

## 7. Một lỗi đáng ghi lại

Khi viết `Bq40z50Gauge`, subcommand MAC của lệnh `Seal` ban đầu bị gán nhầm là `0x0044` (trùng với byte lệnh
MAC 0x44 — dễ nhầm khi tính tay). Giá trị đúng, tính từ hằng số trong mã nguồn đã sinh của `bq40z50-rx`
(`let address = self.base_address + 4468736;`, rồi suy ra subcommand từ `(address>>8)&0xFF` và `address&0xFF`),
là `0x0030`. Bài học: đừng suy luận địa chỉ MAC bằng tay — tính bằng công cụ, và test xuyên suốt với driver
thật mới bắt được loại lỗi "có vẻ hợp lý nhưng sai" này (test ở mức thuần logic, tự mình viết cả hai phía,
đã không phát hiện ra).

## 7b. Xác nhận trên phần cứng thật, và ba lỗi lộ ra khi đó

CP2112 thật + pack HP HT03XL (chip BQ40Z551, 3 cell) — lần đầu chạy ngoài mô phỏng. Đối chiếu với một công cụ
đọc BQ40Z50 khác (độc lập) trên cùng một pack, điện áp pack, dòng điện, SOC, dung lượng còn lại/đầy/thiết kế,
chu kỳ sạc và 3 cell đầu khớp chính xác — xác nhận cả backend CP2112 lẫn adapter đọc đúng trên silicon thật.
Ba điểm lệch so với công cụ kia:

- **Nhiệt độ lệch 0,05 °C, luôn cùng một chiều.** 0 °C = 273,15 K; viết ở thang 0,1 K (đơn vị SBS) là 2731,5 —
  một số có đuôi `.5`. Trừ hằng số đó rồi làm tròn về số nguyên ở thang 0,1 °C (cách cũ) luôn lệch cùng một
  chiều, không bao giờ bù lại — không phải lỗi ngẫu nhiên, mà hệ thống, với MỌI chip SBS dùng quy ước này.
  `TemperatureReading` đổi sang 0,01 °C (`centi_celsius`): `*10` trước rồi mới trừ hằng số nguyên 27315, không
  còn gì để làm tròn. So sánh thực tế: cũ hiện `21.5 °C`, công cụ kia (và bản sửa) hiện `21.45 °C`.
- **Số cell khai lúc mở bị `poll()` bỏ qua hoàn toàn, luôn đọc đúng 4 thanh ghi CellVoltage.** Một lỗi khác
  với lỗi lọc 0 mV bên dưới — test của chính mình không bắt được vì test duy nhất từng có cũng khai 4 cell,
  nên không có gì để phân biệt "đọc đúng số đã khai" với "luôn đọc 4". `Bq40z50Chip` giờ giữ riêng một bản
  `cell_count` để `poll()` dùng, không còn dựa vào độ dài mảng cell trống của lần đọc trước (cách cũ).
- **Cell chưa gắn đọc về 0 mV bị hiện như một cell thật đang ở 0 V.** Pack 3-cell này có `CellVoltage4 = 0` ở
  cả hai công cụ — hợp lý, slot không gắn; nhưng app khai 4 cell (mặc định của UI) nên từng hiện "chênh lệch
  cell" giả, báo động màu đỏ. Giờ `cell_voltages_mv` bỏ mọi giá trị đọc về đúng 0 mV, coi là chưa gắn chứ
  không phải một cell thật.
- **(phát hiện khi soát lại, không phải từ ảnh chụp màn hình) Cờ DSG có thể trùng.** Cả `BatteryStatus` chuẩn
  (SmartBattery) lẫn `OperationStatus` mở rộng của BQ40Z50 đều có bit "đang xả" riêng — hai bit khác thanh ghi,
  không luôn cùng giá trị. Gộp cả hai vào `telemetry.flags` mà không khử trùng sẽ có lúc hiện hai viên "DSG"
  cùng lúc, mô tả khác nhau. Giữ đúng một (lớp SmartBattery chuẩn), bỏ cái ở `flags::operation_flags`.

Bài học chung với lỗi MAC_SEAL ở mục trên: test mô phỏng tự viết cả hai phía (thiết bị giả lẫn điều mình mong
đợi) rất dễ lặp lại cùng một sai lầm ở cả hai phía — chỉ so với phần cứng thật, hoặc một công cụ độc lập khác,
mới bắt được. `OperationStatus`/`SafetyStatus`/`PfStatus` chỉ đọc nên không unit-test trực tiếp được (không có
hàm dựng tuỳ ý an toàn từ bên ngoài `bq40z50-rx`); test cho các cờ này giờ đi qua
`Bq40z50Gauge::with_operation_status`/`with_safety_status`/`with_pf_status` (mới thêm) rồi đọc bằng driver
thật, như mọi test khác trong dự án.

**Chưa xác nhận (cosmetic, không ảnh hưởng số đọc):** tên hiển thị của chip ("BQ40Z50 R5") là tên của driver
đang biên dịch (chọn bằng Cargo feature — xem §3), không phải đọc từ silicon thật — với pack này, chip thật là
BQ40Z551 (driver r5 vẫn đọc đúng vì cùng họ thanh ghi). Đọc đúng tên/phiên bản thật (MAC DeviceType/
FirmwareVersion) chưa làm vì chưa xác nhận chắc bố cục byte phản hồi từ nguồn nào — để dành cho Bước 4 cùng
lúc với thanh ghi.

## 8. Giả định cần xác nhận

| # | Giả định | Vì sao |
|---|---|---|
| A1 | Cách nhận diện "hai word liên tiếp là một khoá" (Sealed/Unsealed) trong `Bq40z50Gauge` là suy luận hợp lý của peaBattery, không phải tài liệu nội bộ của TI. | TI không công khai cơ chế chính xác; driver chỉ gọi đúng 2 lệnh ghi, không có gì xác nhận ngược. |
| A2 | Mức điện áp I²C của BQ40Z50 (có chịu được Arduino Uno 5 V không) chưa được xác nhận — chưa có datasheet BQ40Z50 trong tài liệu dự án. | Khác với BQ25773 (đã xác nhận 1,2–3,3 V từ datasheet), ở đây peaBattery **mặc định thận trọng**: giả sử cần mạch dịch mức, như mọi IC I²C low-voltage khác, cho đến khi có datasheet xác nhận. |
| A3 | Số cell không tự báo qua SBS nên phải nhập tay. | SBS không có lệnh "số cell". |
| A4 | Mỗi lần một pack, một chip, một bus I²C không có chủ khác cạnh tranh. | Chưa tính tới nhiều chủ trên cùng bus. |
