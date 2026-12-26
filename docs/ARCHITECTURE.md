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

Hai họ board: **lập trình được** (ESP32, Uno, RP2040...) chạy firmware nói chung một giao thức
([BRIDGE_PROTOCOL](BRIDGE_PROTOCOL.md)) → một backend (`peabattery-link::SerialBridgeBackend`, đã viết); **cầu
cố định** (CP2112...) có giao thức riêng (USB HID, không phải cổng nối tiếp) → mỗi loại một crate backend
**chưa viết** — `BackendRegistry` đã đủ chỗ cắm, chỉ cần thêm một crate cài `Backend`.

Vì hai trục độc lập: đổi trọng tâm từ chip này sang chip khác (như lần pivot sang BQ40Z50) không phải sửa gì
ở `peabattery-proto`, `peabattery-link`, hay firmware ESP32-C3 — chỉ ví dụ `bridge_probe` đổi địa chỉ/lệnh dò.

## 5. UI đọc được chip theo hai cách

`peabattery-app` có công tắc "Mô phỏng | Qua board". Mô phỏng dùng `peabattery-sim::SimGauge` (có kịch bản
SOC/nhiệt độ và bảo mật, không cần phần cứng). Qua board: liệt kê cổng nối tiếp (`BackendRegistry::enumerate`),
mở (`Backend::open`, chạy trong luồng session vì có thể chặn vài giây), rồi dựng `Bq40z50Chip` trên `BusHandle`
trả về. Số cell nhập tay (1–4) vì SBS không tự báo số cell.

Khoá Unseal/Full Access khi dùng board thật: **chưa có ô nhập khoá** (chỉ có khoá demo cho chip mô phỏng) —
xem ROADMAP. Nút "Niêm phong lại" thì dùng được với cả hai nguồn vì không cần khoá.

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

## 8. Giả định cần xác nhận

| # | Giả định | Vì sao |
|---|---|---|
| A1 | Cách nhận diện "hai word liên tiếp là một khoá" (Sealed/Unsealed) trong `Bq40z50Gauge` là suy luận hợp lý của peaBattery, không phải tài liệu nội bộ của TI. | TI không công khai cơ chế chính xác; driver chỉ gọi đúng 2 lệnh ghi, không có gì xác nhận ngược. |
| A2 | Mức điện áp I²C của BQ40Z50 (có chịu được Arduino Uno 5 V không) chưa được xác nhận — chưa có datasheet BQ40Z50 trong tài liệu dự án. | Khác với BQ25773 (đã xác nhận 1,2–3,3 V từ datasheet), ở đây peaBattery **mặc định thận trọng**: giả sử cần mạch dịch mức, như mọi IC I²C low-voltage khác, cho đến khi có datasheet xác nhận. |
| A3 | Số cell không tự báo qua SBS nên phải nhập tay. | SBS không có lệnh "số cell". |
| A4 | Mỗi lần một pack, một chip, một bus I²C không có chủ khác cạnh tranh. | Chưa tính tới nhiều chủ trên cùng bus. |
