-- Phần trăm truy vấn khớp bị áp lỗi; 100 = luôn luôn (hành vi cũ).
ALTER TABLE dns_faults ADD COLUMN rate INTEGER NOT NULL DEFAULT 100;
