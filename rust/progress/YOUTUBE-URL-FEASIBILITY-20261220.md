# §13.1 · получение материала по YouTube / URL

Дата исследования: 20 декабря 2026.

**Статус YouTube: OPEN. Требование не исключено и не принято.**
Полный путь «один разрешённый ролик → диапазон → получение аудио → отмена,
реальный прогресс и восстановление → recognition» в текущем Rust-продукте
не подтверждён. Открытие страницы, встроенное проигрывание и локальный импорт
не считаются заменой этой интеграции.

## Документированные официальные пути

1. YouTube Data API v3 предоставляет ресурсы и метаданные. В опубликованном
   перечне методов `videos` нет метода получения аудио/видеофайла; `insert`
   загружает видео на сервис. Rust-клиент `google_youtube3` не расширяет этот
   серверный контракт: его `download` относится к captions.
2. IFrame Player API умеет открыть конкретный video ID с startSeconds/endSeconds.
   Это управление проигрывателем. Документированный интерфейс не выдаёт PCM
   или файл для анализа; положение воспроизведения не является прогрессом
   загрузки исходника Pianino.
3. Data Portability API официально экспортирует собственные загрузки пользователя.
   Он поддерживает состояния IN_PROGRESS/COMPLETE/FAILED/CANCELLED и отмену
   незавершённой серверной задачи. При завершении возвращаются download URLs.
   Однако запрос initiate выбирает resources/OAuth scopes, а не один video ID.
   Time filters не поддерживают video-media scopes и не являются диапазоном
   секунд внутри записи. Music media означает собственные загрузки; библиотека
   песен отдельно представлена списком CSV. Экспорт группы личных данных ради
   одного выбранного ролика не предлагается.

Условия YouTube API отдельно ограничивают сохранение копий аудиовизуального
содержимого без предварительного письменного одобрения YouTube. Публичность
ролика сама по себе не доказывает пригодность API-клиента для получения медиа.

## Rust-кандидаты и границы исследования

- `google_youtube3`: реальный Rust-клиент официального Data API, пригоден для
  метаданных, но не решает отсутствие media-download endpoint.
- Документированный `rusty_ytdl 0.7.4` заявляет загрузку и chunk API. Встроенная
  Rust-зависимость `boa_engine` сама по себе не означает поставку отдельного
  JS runtime. Текущая работоспособность на YouTube и вся требуемая приёмка не
  проверялись; заявленный API не выдаётся за готовую интеграцию.
- Ветка, чья документация связывает получение потоков с обработкой защищённых
  параметров проигрывателя, прекращена. Внутренние механизмы подписей, cipher,
  DRM, обход доступа и обход ограничений не исследовались и не реализовывались.
- Rust-обёртка над внешним `yt-dlp` не превращает Python-приложение в согласованный
  Rust runtime. Разрешение отдельной зависимости не доказывает допустимый доступ
  к конкретному медиаресурсу.

Не устанавливались новые зависимости; OAuth приложения, аккаунты, secrets,
cookies и account export не запрашивались. Реальные YouTube медиа не скачивались.
Нет native PASS для контрольного ролика, отказа доступа, плейлиста, Music-ссылки,
удалённого материала или обрыва. Исследование не доказывает невозможность любого
будущего поддерживаемого маршрута.

## Независимый прямой HTTPS-источник

Получение разрешённого публичного аудиофайла непосредственно по HTTPS технически
реализуемо нативным Rust HTTP-клиентом и проверенным декодером. Нужны отдельный
тип источника, потоковая запись, реальные счётчики байтов, cancellation,
проверка URL/перенаправлений, фактического контейнера и пределов, устойчивое
продолжение только неизменившегося ресурса и привязка диапазона/результата к
исходнику. HTTP Range/If-Range не гарантируют возможность продолжения на любом
сервере; изменившийся полный ответ нельзя дописывать к старой частичной записи.

Такой блок пока не реализован и **не является YouTube acquisition**. Действующий
network transport страниц/обложек не объявляется готовым streaming downloader.

## Решение владельца

§13.1 требует явного решения при недостигнутом пути. Текущее решение root:
сохранить исходное требование OPEN и продолжать независимые блоки. Новое
исключение не вводилось. Возможное будущее изменение функции должно отдельно
согласовать доступный способ и его реальные ограничения, а не переименовать
локальный файл или direct HTTPS в YouTube.

## Первичные прямые источники

- Методы videos:
  https://developers.google.com/youtube/data/reference/rest/v3/videos
- YouTube API Developer Policies, раздел III.E:
  https://developers.google.com/youtube/terms/developer-policies
- IFrame Player API:
  https://developers.google.com/youtube/iframe_api_reference
- YouTube/Music export schema:
  https://developers.google.com/data-portability/schema-reference/youtube
- Portability initiate:
  https://developers.google.com/data-portability/reference/rest/v1/portabilityArchive/initiate
- Portability state:
  https://developers.google.com/data-portability/reference/rest/v1/archiveJobs/getPortabilityArchiveState
- Portability cancel:
  https://developers.google.com/data-portability/reference/rest/v1/archiveJobs/cancel
- Поддержанные time-filter scopes:
  https://developers.google.com/data-portability/user-guide/time-filter
- Требования к публикации Portability-приложения:
  https://developers.google.com/data-portability/user-guide/overview
- Авторская документация Rust Data API client:
  https://docs.rs/google-youtube3/latest/google_youtube3/
- Авторская документация Rust-кандидата, только заявленный публичный API:
  https://docs.rs/crate/rusty_ytdl/0.7.4
- Авторское описание внешней downloader-обёртки:
  https://docs.rs/yt-dlp/latest/yt_dlp/
- Обычный Rust HTTP streaming:
  https://docs.rs/reqwest/latest/reqwest/struct.Response.html
- HTTP If-Range:
  https://www.rfc-editor.org/rfc/rfc9110.html#section-13.1.5

Выводы по отсутствующему endpoint и несовпадению single-video сценария сделаны
из опубликованных контрактов; это не результат успешной загрузки или попытки
обойти недоступность сервиса.
