OpenArc 0.6.1 giữ video trong tầm mắt khi bạn rời cửa sổ, chạy lại được các tiện ích mở rộng Manifest V2 và cho bạn chọn phiên bản trên Windows và Linux.

## Trên máy tính

- Khi bạn rời cửa sổ lúc video đang phát, video sẽ chuyển sang Hình trong hình. Khi bạn quay lại, video trở về tab của nó. Bạn có thể tắt tính năng này bằng một cài đặt trong mục Nâng cao.
- Nút Quay lại tab trong Hình trong hình giờ đây đưa cửa sổ OpenArc lên trước.
- Các tiện ích mở rộng Manifest V2 vẫn tiếp tục hoạt động, kể cả bản uBlock Origin đầy đủ.
- Bảng điều khiển bên của tiện ích mở rộng thay đổi theo từng tab đã mở lại được, và các cửa sổ bật lên tự đóng nay biến mất đúng cách. Tiện ích mở rộng đã ghim và các nút trên thanh công cụ có chung hình dạng và hiệu ứng khi di chuột.
- Tác nhân có thể đăng nhập bằng thông tin đăng nhập trong 1Password của bạn. Với mật khẩu đã lưu trong OpenArc, bạn xác nhận mỗi ngày một lần cho từng tác nhân.
- Các tab chạy nền có đồ họa 3D trả lại bộ nhớ video đã dùng.
- Biểu tượng trang web vẫn nằm trên thanh bên sau khi mất kết nối.
- Những chữ cái có phần đuôi, chẳng hạn như g và y, không còn bị cắt mất trong nhãn và trường văn bản.
- Chúng tôi đã rà soát giao diện ở 46 ngôn ngữ, sửa các thuật ngữ sai và dịch những phần còn để tiếng Anh.

## Mac

- Dùng mã khóa từ Chuỗi khóa iCloud và 1Password qua cửa sổ của Google Chrome. OpenArc đề xuất mã khóa của mình trước. Cài đặt này được bật khi máy đã cài Google Chrome.
- Chip Apple Silicon và Intel nay có bản tải về riêng, mỗi bản nhỏ đi khoảng một nửa. Ảnh đĩa Đa năng vẫn có sẵn, và các bản cập nhật sẽ chọn đúng bản dựng cho máy Mac của bạn.
- Cài đặt bằng Homebrew: `brew install levochkaa/tap/openarc`.

## Windows và Linux

- Chọn phiên bản trong Cài đặt ▸ Cài đặt chung. Phiên bản mặc định chỉ có nhân Chrome và tải về nhẹ hơn. Phiên bản Đầy đủ có thêm Ladybird. Hai phiên bản còn lại chỉ có Ladybird hoặc chỉ dùng chế độ xem web của hệ thống.
- Các bản Windows và AppImage cài từ trước bản 0.6.1 vẫn ở phiên bản Đầy đủ. Gói `openarc` cho apt và dnf không còn kèm Ladybird: hãy cài `openarc-full` để giữ lại.

## Linux

- Trên Linux, bạn cũng có thể cài OpenArc bằng Flatpak, Nix hoặc PKGBUILD của Arch.
- Tính năng nhập tìm được các thư mục hồ sơ kiểu mới của Firefox và LibreWolf trên Linux.
