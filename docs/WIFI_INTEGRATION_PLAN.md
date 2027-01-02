# Kế hoạch tích hợp Wi-Fi/TCP phía app (peaBattery)

Đối chiếu `BRIDGE_PROTOCOL.md` (bản mới) và `APP_WIFI.md` với code hiện tại, chỉ ra đúng chỗ cần sửa/thêm ở
từng crate, và một quyết định kiến trúc cần chốt trước khi viết — phần còn lại trong tài liệu này giả định đã
chốt theo hướng đề xuất.

## 0. Đã xác nhận trong sandbox (không cần làm lại)

- `mdns-sd` 0.23 (crate `APP_WIFI.md` §2 gợi ý) biên dịch sạch, phụ thuộc thuần Rust (`mio`, `socket2`,
  `if-addrs`, `flume`...), không cần thư viện hệ thống nào — dùng được.
- Thiết kế `peabattery-link::Link` (`Read + Write + Send` + `set_read_timeout`) đã đủ tổng quát: `TcpStream`
  cài `Read`/`Write` sẵn, có `set_read_timeout(Option<Duration>)` sẵn — viết `TcpLink` chỉ là một lớp bọc mỏng,
  không phải sửa `BridgeClient`/`Channel`/`FrameReader` (chúng đã generic theo `L: Link`, không biết gì về
  serial hay TCP). Đây là chỗ kiến trúc cũ trả công: thêm hẳn một họ đường truyền mới mà tầng giao thức không
  đổi dòng nào.

## 1. So với bản `BRIDGE_PROTOCOL.md` cũ của dự án

Không đổi: khung COBS, CRC16, `HELLO`/`HELLO_OK`/`TRANSFER`/`TRANSFER_RESULT`/`ERROR` (đúng y số hiệu `kind` và
`Status` đang có trong `peabattery-proto::message` — đã kiểm lại, khỏi đổi số).

Mới hoàn toàn: `INFO`/`INFO_OK` (0x20/0xA0), `MODE`/`MODE_RESULT` (0x21/0xA1), board `RP2040 bản mini`, và toàn
bộ phần Wi-Fi/TCP ở `APP_WIFI.md`. `peabattery-proto` hiện **chưa có** bốn kind này — cần thêm cả encode lẫn
decode (xem §3).

**Một chỗ lệch đáng nói:** dòng Arduino Uno trong bản mới vẫn ghi "BQ25773 dùng mức tham chiếu I²C 1,2–3,3 V"
— dự án đã bỏ BQ25773 từ Bước 3 (xem ARCHITECTURE §0), có thể đây là dòng cũ chưa cập nhật bên phía tài liệu
nguồn. Không tự sửa file này (đã nói dùng bản bạn gửi thay bản cũ) — chỉ nêu ra để bạn xem lại gốc nếu cần.

## 2. Quyết định cần chốt trước: tách trạng thái "mạch" khỏi "pin"

Đây là thay đổi lớn nhất, và là thứ duy nhất trong kế hoạch này mình đề xuất xong rồi **dừng lại hỏi** trước
khi đổi, vì nó đổi hình dạng `SessionEvent` — API công khai mà `peabattery-app` đang dùng.

**Vì sao không làm được bằng cách vá nhỏ:** `session.rs` hiện chỉ có một khái niệm "kết nối" — mở chip xong là
`Connected`, lỗi liên tiếp quá `max_consecutive_errors` thì `Disconnected`, hết. `APP_WIFI.md` §3 lại cần **hai
trạng thái độc lập**: mạch `Đã kết nối` trong khi pin `Không phản hồi` (rút dây pin, mạch vẫn sống) phải hiển
thị được cùng lúc, không được cả hai cùng rớt về "mất kết nối". Quan trọng hơn: điều này không chỉ đúng với
Wi-Fi — `APP_WIFI.md` viết rõ "Chưa gắn dây pin thì mọi lần đọc trả status 1. Đó là Không phản hồi, không phải
mất kết nối", và điều đó đúng với serial/CP2112 y hệt. Nên đề xuất: **áp dụng cho mọi backend**, không riêng
Wi-Fi, để không có hai hành vi khác nhau tuỳ cách đang nối.

**Đề xuất cụ thể** (trong `peabattery-core`):

```rust
// bus.rs — thêm một giá trị, đúng một chỗ hiện đang gộp nhầm hai nghĩa khác
// nhau vào BusError::Bus: status 2 (lỗi dây thật) và status 5 (đường kia
// đang bận) hiện map chung vào Bus ở client.rs — cần tách.
pub enum BusError {
    Nack,
    Timeout,
    Bus,              // lỗi dây thật (status 2) — lỗi PIN
    Busy,             // mới: bên kia (USB/Wi-Fi) đang giữ bus (status 5) — lỗi MẠCH, không phải pin
    ArbitrationLoss,
    Link,
    Invalid,
    Unsupported,
}

// session.rs — SessionEvent tách làm hai dòng sự kiện thay vì một
pub enum SessionEvent {
    Link(LinkState),                                    // thay Connected/Disconnected
    Battery(BatteryState),                               // mới
    Telemetry(Telemetry),                                // như cũ, chỉ phát khi Battery::Responding
    SecurityResult { command: SecurityCommand, outcome: Result<SecurityState, ControlError> }, // như cũ
}

pub enum LinkState {
    Connecting,
    Connected { chip: ChipDescriptor, info: ChipInfo },
    Busy,                         // BusError::Busy — tạm thời, không phải pin, không phải mất kết nối
    Disconnected(DisconnectReason),
}

pub enum BatteryState {
    Unknown,           // chưa đọc lần nào, hoặc Link vừa rời Connected
    Responding,
    NotResponding,     // BusError::Nack khi thăm dò
    WiringFault,       // BusError::Bus (lỗi dây thật)
}
```

Quy tắc: `BusError::Nack`/`Bus` không bao giờ làm `consecutive_errors` tăng hay kết thúc session — chỉ đổi
`BatteryState`. Chỉ `BusError::Link`, hoặc Timeout lặp lại (giống cơ chế `max_consecutive_errors` hiện có,
nhưng giờ chỉ tính lỗi **mức đường truyền**, không tính lỗi pin) mới dẫn tới `Disconnected`. `BusError::Busy`
không đổi `BatteryState`, chỉ đổi `LinkState` sang `Busy` rồi quay lại `Connected` khi hết bận — không đếm vào
bất cứ giới hạn nào (bên kia tự nhả sau 3 s theo ghi chú của `APP_WIFI.md`).

**Ảnh hưởng:** `peabattery-app::app.rs` phải viết lại phần khớp `SessionEvent` (hiện match trên
`Connected`/`Telemetry`/`Disconnected`), và tách `LinkState` khỏi khái niệm "đã kết nối = có pin" đang gắn liền
trong `content()`/`topbar()` hiện tại. Các test của `session.rs` (6 test) và `peabattery-sim` (2 test tích
hợp) cũng cần viết lại theo model mới. Không đổi gì ở `peabattery-chip-bq40z50`/`peabattery-adapters`/
`peabattery-cp2112` — chúng chỉ trả `Result<_, DeviceError>` như cũ, `session.rs` là nơi duy nhất diễn giải.

Mình sẽ đợi bạn gật đầu phần này (hoặc sửa nếu bạn muốn hình dạng khác) rồi mới đổi — các phần sau (§3–§6)
không phụ thuộc quyết định này, làm trước được.

## 3. `peabattery-proto` — thêm 4 kind, không đổi gì đang có

**✅ Đã làm phần lõi** (mã hoá/giải mã thuần, test không cần `Server`): `message.rs` có
`kind::{INFO: 0x20, INFO_OK: 0xA0, MODE: 0x21, MODE_RESULT: 0xA1}`, `mode::{USB_ONLY, WIFI}`, `ModeResult` (6
biến thể đúng bảng đặc tả), `ModeStatus`, `encode_mode_result`/`decode_mode_result`. `INFO`/`INFO_OK` làm trên
`&str` trực tiếp như đề xuất — không dùng struct `InfoFields` như phác thảo ban đầu, mà đơn giản hơn:
`parse_info(body) -> impl Iterator<Item = (&str, &str)>` (tách dòng bằng `core::str::from_utf8` +
`str::lines`/`split_once('=')`, bỏ qua dòng hỏng hoặc body không phải UTF-8 — không phải lỗi cứng) và
`encode_info(entries, out)` để ghi ngược lại. 9 test mới, `cargo test -p peabattery-proto`: 17 test pass,
`clippy` sạch.

**Chưa làm, để dành khi viết `TcpLink`/`TcpBridgeBackend` (§4):** nối hai kind này vào `Server::handle_frame`
và `BoardInfo`/`device::serve`, để test được toàn luồng INFO/MODE qua `MemoryLink` giống `HELLO`/`TRANSFER`
hiện có, và để `BridgeClient` có hai method `info()`/`mode()`/`set_mode()` gọi được từ cả serial lẫn TCP. Lùi
việc này lại vì bên nhận thật (firmware) chưa tồn tại — nối vào `Server` bây giờ mới chỉ là tự kiểm mình với
chính mình; gộp chung với lúc viết `TcpBridgeBackend` cho có một lý do thật để dùng (dò/đổi chế độ qua Wi-Fi)
thì test sẽ có ý nghĩa hơn.

## 4. `peabattery-link` — `TcpLink` + `TcpBridgeBackend` + mDNS

- `tcp.rs` (mới): `TcpLink(TcpStream)` cài `Link` — `set_read_timeout` gọi thẳng
  `TcpStream::set_read_timeout`; bật `TCP_NODELAY` lúc tạo (yêu cầu của `APP_WIFI.md` §1). Độ dài code ước
  tính: nhỏ, vài chục dòng, nhờ `Link` đã tổng quát sẵn (xem §0).
- `discovery.rs` (mới, feature `mdns`): bọc `mdns_sd::ServiceDaemon`, dò `_peabms._tcp.local.`, trả về danh
  sách `(id, tên, host, port, fw)` từ TXT/SRV/A record theo đúng bảng ở `APP_WIFI.md` §2. Ghi nhớ `id` (MAC,
  12 hex) người dùng đã chọn — việc "nối theo `id`, bỏ qua IP đổi" thuộc về tầng backend, không phải UI.
- `TcpBridgeBackend: Backend`: `enumerate()` gọi `discovery`, mỗi kết quả dò được là một `Endpoint` (path =
  `host:port`, kèm `id` trong label hoặc một trường mở rộng — `Endpoint` hiện chỉ có `{backend, path, label}`,
  có thể cần thêm một trường `id: Option<String>` để nhớ/so khớp xuyên qua lần dò lại, vì `path` (host:port)
  tự nó đổi khi IP đổi). `open()` mở `TcpStream::connect`, `BridgeClient::connect(...)` như serial, nhưng
  `set_timeout(Duration::from_secs(2))` thay vì mặc định 500 ms.
- Chờ mở (`TcpStream::connect`) nên có timeout riêng (đề xuất 3–4 s, khớp kiểu "kiên nhẫn" đã dùng cho HELLO
  serial) vì một IP cũ không còn mạch ở đó sẽ treo lâu nếu không đặt.
- Ô nhập tay `host[:port]` (`APP_WIFI.md` §2 mục 3): không phải việc của backend — UI tự tạo một `Endpoint`
  từ chuỗi người dùng gõ (mặc định cổng 3333 nếu không gõ `:port`) rồi gọi thẳng `backend.open()`, không qua
  `enumerate()`.
- Backoff khi mất kết nối (giãn cách 1–10 s, dò lại địa chỉ mỗi lần — `APP_WIFI.md` §1): đây là hành vi của
  **ai đang giữ session**, không phải của backend tự nó — thuộc về `session.rs`/hoặc một lớp mỏng giữa
  `peabattery-app` và `session::spawn` biết gọi lại factory sau khi `Disconnected` vì lỗi đường truyền.
  Hiện `session::spawn` chỉ chạy một lần tới khi `Disconnected` rồi dừng hẳn — cần một wrapper "tự nối lại"
  (mới, có thể đặt trong `peabattery-core` cạnh `session` vì không phụ thuộc UI) thay vì nhúng logic này vào
  `peabattery-app`.

`BridgeClient<L>` có thêm hai method `info()`/`mode()`/`set_mode()` (§3), dùng được cho cả serial lẫn TCP vì
generic theo `L` — không cần nhân đôi.

## 5. `peabattery-core` — việc thêm, ngoài phần §2

- `Endpoint` thêm `id: Option<String>` (xem §4) — không phá API cũ vì chỉ thêm trường (serial vẫn để `None`).
- `session`: wrapper tự nối lại với backoff tăng dần (§4) — việc mới, không thay cái đang có, vì serial cũng
  có lợi từ việc này (rút USB rồi cắm lại hiện không tự nối lại).

## 6. `peabattery-app` — UI

- Nguồn kết nối thêm "Wi-Fi" bên cạnh "Mô phỏng | Serial | CP2112" → bốn lựa chọn. Danh sách thiết bị Wi-Fi
  dò được (tên, host, `id`, `fw` — `APP_WIFI.md` §2 mục 2) cộng một ô nhập tay `host[:port]` luôn hiện, không
  điền sẵn IP nào (đúng mục 3).
- Hai chỉ báo tách biệt ở topbar thay vì một: trạng thái mạch (chấm màu + chữ, 5 giá trị của `LinkState`) và
  trạng thái pin (`BatteryState`) — hiện tại chỉ có một chấm gộp chung. Khi pin `Không phản hồi`/`Unknown`,
  giữ số liệu cũ, làm mờ, kèm giờ đọc cuối (`APP_WIFI.md` §3: "có thể giữ số liệu cũ, làm mờ, kèm giờ đọc").
- Nút chuyển `usb_only`/`wifi` (chỉ hiện khi đang nối qua Serial, ẩn khi qua Wi-Fi/CP2112/mô phỏng — mục 4):
  gọi `MODE`, xử lý `result` 0–5 theo đúng bảng, và cả chuỗi "đóng cổng → chờ 1 s → mở lại (thử tới 15 s) →
  bắt tay lại → hỏi `MODE` để xác nhận" khi `result = 1`.
- Panel "Chi tiết thiết bị" (`INFO`, mục 6): bảng khoá=giá trị, ẩn hẳn nếu board trả `ERROR` cho `INFO`.

## 7. Thứ tự đề xuất

1. **§3** (proto) — không phụ thuộc gì, làm trước, có test ngay bằng `Server`/`device::serve` như mọi kind
   khác hiện có.
2. **§2** (tách Link/Battery state) — chốt hình dạng rồi đổi `session.rs` + test của nó; làm trước §4/§6 vì
   cả hai đều dựa trên model mới.
3. **§4** (`TcpLink`/`TcpBridgeBackend`/mDNS) + backoff tự nối lại — test bằng `TcpListener` cục bộ
   (loopback, không cần mạng thật) giống cách `MemoryLink` đang test serial.
4. **§6** (UI) — nguồn Wi-Fi, hai chỉ báo, nút MODE, panel INFO.
5. Thử trên ESP32-C3 thật khi có board (Bước 3f trong ROADMAP) — lúc đó mới kiểm được mDNS/TCP với firmware
   thật, phần còn lại test được hết bằng mô phỏng.

## 8. Câu hỏi/giả định cần bạn xác nhận

- **§2 là quyết định chính cần bạn duyệt** — hình dạng `LinkState`/`BatteryState` ở trên là đề xuất, không
  phải đã chốt.
- `Endpoint.id` (mới) — ổn không, hay bạn muốn nhớ theo cách khác (ví dụ UI tự lưu map `tên hiển thị → id`
  thay vì backend mang theo)?
- Wrapper "tự nối lại" (§4/§5) đặt ở `peabattery-core` (dùng chung mọi backend) hay bạn muốn nó ở
  `peabattery-app` (chỉ ảnh hưởng UI, core giữ nguyên "một lần, dừng khi Disconnected")?
- Dòng BQ25773 ở bảng "Ghi chú theo board" (xem §1) — giữ hay sửa ở tài liệu gốc phía bạn?
