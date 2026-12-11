# Этап E: подготовка Full/Update 3.18.7
Отдельная упаковка, без новой сборки и без повторного запуска всего native QA.

Зафиксирован успешный run 48871426979 (commit a6977f2f): фактические логи подтверждают core 179/179, Performance UI 132/132, Neon 222/222, focused 14 010/14 010, retained 20 148/20 148. Capture UNAVAILABLE. Вручную скриншоты в текущем сеансе не просмотрены.

Workflow получает ровно один ранее проверенный runtime archive из оригинального GitHub Actions artifact, проверяет его digest, принадлежность run, все 65 native gate receipts и их оригинальные логи/хэши скриншотов, детерминированный build и PE-версии. Затем сверяет публичный Full 3.18.6 и 195 внутренних хэшей, формирует два неподписанных архива. Update содержит ровно 24 production files + manifest. Full наследует 128 неизменных песен, лицензии, portable marker и существующий launcher; изменяются только production runtime, README и package metadata, добавляются новые release notes. Официальный trust anchor сохраняется byte-for-byte. Никаких секретов, signing, записи в Drive, публикации или замены stable feed.

После успешной упаковки остаются visual review, actual system DPI, реальный аппаратный/игровой тест, отдельный 3.18.6 readback, signing/closed-stage native upgrade & rollback с действующим RSA3072, и отдельный postpublication readback. Неподписанные пакеты не являются релизом.
