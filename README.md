# Đồng hồ đếm ngược tắt máy (Countdown Timer)

Ứng dụng đồng hồ đếm ngược hẹn giờ tắt máy tính, xây dựng bằng **Next.js (App Router, Static Export)** và đóng gói thành ứng dụng Windows desktop với **Electron**.

## Tính năng

- Chọn nhanh các mốc thời gian đếm ngược: **10 phút, 15 phút, 30 phút, 1 tiếng, 1 tiếng rưỡi, 2 tiếng**.
- Cộng thêm thời gian trực tiếp trong lúc đang đếm: **+5m, +10m, +15m, +30m**.
- Hiển thị đồng hồ thời gian thực và **thời gian tắt máy dự đoán**.
- Hủy và bắt đầu lại bộ đếm bất kỳ lúc nào.
- Hộp thoại xác nhận trước khi kích hoạt hẹn giờ tắt máy (ở giao diện `/desktop`).
- Giao diện tối (Dark Mode) sử dụng Tailwind CSS và shadcn/ui.

## Công nghệ sử dụng

- **Frontend**: Next.js 14 (`output: 'export'`), React 18, TypeScript 5
- **Styling & UI**: Tailwind CSS 3, shadcn/ui (Radix UI), Lucide Icons, `next-themes`
- **Desktop**: Electron 28, `electron-builder` (NSIS installer cho Windows)

## Cấu trúc dự án

```text
countdown-timer/
├── app/
│   ├── layout.tsx              # Root layout (Dark theme, metadata)
│   ├── globals.css             # Tailwind CSS & biến màu theme
│   ├── page.tsx                # Giao diện chính (/) — bản web/demo
│   └── desktop/
│       └── page.tsx            # Giao diện (/desktop) — có Dialog xác nhận & gọi electronAPI
├── electron/
│   ├── main.js                 # Entry point Electron (BrowserWindow 450×600)
│   ├── preload.js              # Context bridge expose window.electronAPI
│   └── icon.ico                # Biểu tượng ứng dụng Windows
├── lib/
│   ├── electron-integration.ts # Helper gọi lệnh shutdown/cancel qua child_process
│   └── utils.ts                # Tiện ích cn() gộp class Tailwind
└── components/
    ├── theme-provider.tsx      # Wrapper cho next-themes
    └── ui/                     # Bộ component shadcn/ui
```

## Cài đặt & Chạy dự án

### Yêu cầu

- Node.js >= 18
- npm

### 1. Cài đặt dependencies

```bash
npm install
```

### 2. Chạy chế độ Web (Development)

```bash
npm run dev
```

Mở trình duyệt tại `http://localhost:3000` (bản web) hoặc `http://localhost:3000/desktop` (bản giao diện desktop).

### 3. Build static & chạy với Electron

```bash
npm run build
npm run electron-dev
```

### 4. Đóng gói bộ cài Windows (`.exe`)

```bash
npm run electron-build
```

Bộ cài NSIS (`Đồng hồ đếm ngược tắt máy Setup 1.0.0.exe`) sẽ được xuất ra thư mục `dist/`.

## Ghi chú phát triển

- `electron/main.js` hiện đang load `out/index.html` (route `/`). Để kích hoạt đầy đủ luồng tắt máy thực tế trên desktop qua IPC, cần gắn `preload.js` vào `BrowserWindow`, đăng ký `ipcMain.handle('shutdown-computer' / 'cancel-shutdown')` trong `electron/main.js`, và trỏ giao diện khởi động sang `/desktop`.
