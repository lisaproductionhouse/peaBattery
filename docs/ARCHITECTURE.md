# Kiến trúc peaBattery

## 1. Hai trục độc lập: chip và board

- **Chip**: nhiều dòng, bắt đầu với bộ sạc TI BQ25773; sau này thêm nhiều bộ sạc khác và đồng hồ pin (BQ40Z50).
- **Board cầu nối**: ít nhất ESP32, CP2112, Arduino Uno; ứng dụng không phụ thuộc cứng vào board nào.

Thêm chip không đụng board, thêm board không đụng chip, và cả hai không đụng UI (trừ khi thêm *lớp* thiết bị mới).

```
 peabattery-app (GPUI): trang theo LỚP thiết bị
        │ SessionEvent ▲ / lệnh ▼
 peabattery-core: session ── dyn Chip ◄── Registry<ChipSpec>        (trục chip)
                              │ adapter riêng từng chip ── peabattery-adapters (trait chuẩn)
                              ▼ BusHandle: embedded-hal(-async) I2c
                  I2cTransport + TransportCaps ◄── BackendRegistry  (trục board)
                   │                    │
     peabattery-link (giao thức chung)  backend CP2112 (sau này, HID)
     ESP32-C3 · Arduino Uno · RP2040...
```

## 2. Lớp thiết bị và mô hình số đo

`Telemetry` là phong bì chung: `body` (`Charger` | `Gauge`), nhiệt độ, `flags` (cờ của chip), `notices` (vì sao
một số đo vắng mặt). Bộ sạc và đồng hồ pin không dùng chung một struct "vạn năng" vì dữ liệu khác hẳn: bộ sạc có
đầu vào / hệ thống / pin và giai đoạn sạc; đồng hồ pin có cell, SOC, SOH. Số đo đặc thù của chip đi vào
`extras` và UI chỉ hiển thị.

UI chọn trang theo lớp. **Thêm một bộ sạc mới không phải sửa UI.**

## 3. Trục chip

- `Chip`: `descriptor` · `identify` · `poll` (không bao giờ ghi) · `maintain` (ghi "duy trì", có kiểm soát).
- `ChipSpec` = mô tả tĩnh + cách gắn (`Virtual` | `I2c { default_address }`) + hàm mở; đăng ký vào `Registry`.
- `Capability` quyết định UI bật/tắt gì, không `if chip == ...`.
- Trait đồng bộ, một luồng mỗi session; driver async (`bq25773`, `bq40z50-rx`) bọc bằng `block_on` trong adapter.

**Thêm chip:** (1) crate `peabattery-chip-<tên>` cài `Chip` trên driver; (2) đổi số đo/cờ về mô hình của lớp;
(3) đăng ký `ChipSpec`; (4) test trên bộ mô phỏng mức thanh ghi.

Các bộ sạc TI cùng họ (BQ25710/13/20/23/73) giống nhau về *khái niệm* nhiều hơn về *bản đồ thanh ghi* (và khác
giao thức: SMBus 0x09 hoặc I²C 0x6B), nên dùng chung mô hình `ChargerReadings`, mỗi chip một adapter. Chỉ tách
mã chung khi đã thấy lặp lại thật.

## 3b. Trait chuẩn `embedded-batteries`

Hai driver hiện có cài `embedded-batteries-async` 0.3.4 (bản async của bộ trait chuẩn). `peabattery-adapters`
viết phần chung một lần trên các trait đó:

| Trait chuẩn | Được gì ngay | Phần vẫn phải viết riêng |
|---|---|---|
| `SmartBattery` | `SmartBatteryChip`: nhận dạng, áp/dòng pack, SOC, dung lượng, thời gian, cờ BatteryStatus | điện áp từng cell, thanh ghi mở rộng, data flash |
| `Charger` | `StandardDriver`: đặt dòng/áp sạc, chip trả giá trị xác nhận | **toàn bộ telemetry** (trait chỉ có hai lệnh ghi), watchdog, ADC, cờ |

Lưu ý khi thêm driver:

- Trait quy ước chuỗi tên kết thúc bằng NUL, nhưng `bq40z50-rx` 0.9.0 trả nguyên *block read* SMBus (byte độ dài
  đứng trước). `sbs_string` nhận cả hai; có test ghi lại hành vi này.
- Driver chỉ cài bản *blocking* cần một lớp bọc nhỏ sang bản async (chưa viết vì chưa có driver nào như vậy).
- Các feature `r1/r3/r4/r5` của `bq40z50-rx` không loại trừ nhau (mỗi revision một kiểu), nên có thể chọn
  revision lúc chạy.

## 4. Trục board

- `I2cTransport`: một giao dịch I²C nguyên khối + `TransportCaps` (byte ghi/đọc tối đa, repeated start).
- `BusHandle` kiểm giới hạn **trước khi gửi**: vài thư viện (Arduino `Wire`) cắt cụt mà không báo lỗi.
- `Backend`: `enumerate()` → `Endpoint`, `open()` → `BusHandle` + thông tin board; đăng ký vào `BackendRegistry`.
- Quét I²C bằng đọc 1 byte nên chạy được trên mọi board, không cần lệnh riêng trong giao thức.

Hai họ board: **lập trình được** (ESP32, Uno, RP2040...) chạy firmware nói chung một giao thức
([BRIDGE_PROTOCOL](BRIDGE_PROTOCOL.md)) → một backend; **cầu cố định** (CP2112...) có giao thức riêng → mỗi loại
một crate backend. App chỉ đăng ký backend lúc khởi động; backend là feature tuỳ chọn khi build.

## 5. Session và cổng ghi

Mọi truy cập chip đi qua một luồng (bus tuần tự). `AccessMode` là chốt duy nhất cho việc ghi:

| Chế độ | Được làm |
|---|---|
| `ObserveOnly` (mặc định) | chỉ `poll` |
| `Maintain` | thêm `maintain` (BQ25773: bật ADC, làm mới watchdog) |
| `Control` | thay đổi cấu hình (Bước 5) |

`maintain` không bao giờ đổi dòng/áp sạc.

Lệnh đặt dòng/áp (`SessionHandle::set_charge`) phải qua `control::authorize`: cần `Control` **và** giới hạn của
pack (`ChargeLimits`); chưa khai giới hạn thì chỉ cho tắt sạc (ghi 0). Kết quả trả về là giá trị chip xác nhận.

## 6. BQ25773: những điểm định hình thiết kế (theo datasheet và `device.ddsl`)

- **ADC tắt sau cấp nguồn** → không thể vừa "chỉ đọc" vừa có điện áp/dòng nếu chưa ai bật; UI nói rõ và để
  người dùng chọn `Maintain`.
- **Watchdog 175 s** (tắt/5/88/175 s): hết hạn thì dòng sạc về 0, ADC và OTG tắt. Làm mới bằng `WD_RST`, ghi
  `CHARGE_VOLTAGE`/`CHARGE_CURRENT`, hoặc cập nhật `WDTMR_ADJ`.
- Thanh ghi 16-bit phải ghi **LSB rồi MSB trong một giao dịch**; ghi MSB trước bị bỏ qua → cầu nối không được
  tách hay xen giao dịch.
- Thang đo dòng phụ thuộc điện trở cảm biến (bit `RSNS_RSR`/`RSNS_RAC`) → cần "hồ sơ board" và cảnh báo khi bit
  không khớp phần cứng.
- `MANUFACTURE_ID` 0x40, `DEVICE_ID` 0x09 ở 0x2E/0x2F → dùng để dò chip.
- Nếu trên bus còn một chủ khác (EC của máy), công cụ nên giữ `ObserveOnly`.

## 7. Ghi cấu hình an toàn (Bước 5)

Đã có: cổng quyền + giới hạn pack, ghi qua trait `Charger`, nhận giá trị xác nhận. Còn lại cho Bước 5: nhập hồ
sơ pack trên UI, hộp xác nhận, lưu giá trị cũ, nhật ký, và đọc lại so sánh cho các tham số ngoài trait. Với data flash của BQ40Z50 (ghi theo khối ≤ 32 byte,
không nguyên tử) thêm sao lưu cả vùng và khôi phục toàn vùng.

## 8. Mô phỏng và kiểm thử

| Tầng | Dùng để |
|---|---|
| `SimCharger` / `SimGauge` (mức `Chip`) | phát triển UI, test session |
| `Bq25773Registers`, `SbsBattery` (mức thanh ghi/lệnh) + driver thật | test adapter không cần mạch |
| Cầu mô phỏng (`serve` + `MemoryLink`) | test giao thức, giới hạn board nhỏ, mất/trễ phản hồi |

Chưa kiểm chứng: cửa sổ GPUI thật (chỉ biên dịch + clippy), phần cứng thật, firmware ESP32-C3.
