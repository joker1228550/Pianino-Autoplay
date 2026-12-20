# Native закрытие Updates между Begin и Grant: готовый gate

Дата: 20 декабря 2026. Подготовлены контроллер, независимый reader, workflow и
изолированный scheduling helper. Локальная ограниченная проверка **PASS**;
сам новый Windows-маршрут ещё не выполнен. Этот документ не закрывает native
приёмку page abandonment.

## Управляемая точка обычного маршрута

Обычный Studio из исходного Portable C отправляет BeginReturn после одного
нажатия настоящей кнопки Restart на странице Updates. Реальный Setup Owner
принимает этот пакет и формирует обычный ReturnGranted. Только отдельная
сборка helper с `current_owner_schedule` удерживает доставку уже поставленного
в outbox неизменённого Grant. Ни запрос, ни ticket, ни ответ не создаются
контроллером вместо приложения/Owner.

Контроллер получает сигнал удержания, проверяет настоящие HWND/контролы
страницы и один раз нажимает её Cancel. Он подтверждает уничтожение страницы,
включённое главное окно и живые прежние Studio/helper/Setup. Снятый после
этого raw trace должен точно совпадать с префиксом до Grant. Только затем
контроллер разрешает доставку. Обычный Studio обязан сам отправить CancelReturn,
а Owner — подтвердить его. До этого места запрещены Commit, Apply и публикация B.

Далее контроллер проверяет Home того же A, открывает новую страницу Updates
и один раз нажимает новый Restart. Только свежий ticket может привести к
нормальному выходу A/helper, созданию B, его реальной готовности Home →
«Моя музыка» и принятию. Старые C18/D19 Portable и их source/digest pins
используются без перестройки или переименования идентичности.

## Изоляция и время

Scheduler компилируется только при сочетании
`current_setup,current_setup_test,current_owner_schedule`. Одновременный
`current_native_proof` запрещён compile guard. Обычные существующие helper
сборки не содержат этот модуль. Код и байты production Studio не изменены;
его исходный таймаут owner-запроса остаётся пять секунд.

Два неназванных manual-reset события создаются контроллером в несигнальном
состоянии. В Setup передаются только их handles через явный список
наследования и test-only CLI. Setup принимает handles во владение и сразу
снимает признак наследования; дальнейшие процессы запускаются с прежним
ограниченным HANDLE_LIST, в который эти события не входят. Проверки
DuplicateHandle и CompareObjectHandles связывают каждый handle с исходным
объектом контроллера и исключают перестановку/алиас событий. Это проверяется
до маршрута и во время удержания; generation и реальный номер Begin также
попадают в trace. Названных глобальных событий нет.

Win32 [CompareObjectHandles](https://learn.microsoft.com/en-us/windows/win32/api/handleapi/nf-handleapi-compareobjecthandles)
используется по документированному контракту сравнения underlying kernel
objects. Целевой runner — Windows Server 2022.

Оба лимита — native helper и контроллера — ограничены двумя секундами.
Helper опрашивает событие с timeout 0 и не блокирует оконный callback.
Достижение границы, поздний release, неверная generation или повторное
arm в незавершённой фазе приводят к отказу. Таймаут не продлевается;
повторов действий нет. Фотографирование не вставлено внутрь короткого
удержания: там сохраняются реальные control observations и raw trace.

## Контракт доказательства

Reader требует ровно один `SCHEDULE_HOLD` после фактического RX Begin1,
ровно один `SCHEDULE_RELEASE` до TXQ Grant1, затем Cancel2/ACK и лишь после
нового отдельного Restart — Begin3/Commit4. Он проверяет identity всех
пакетов, порядок trace, фактические UI действия, kernel-object bindings,
HWND destruction, process exits и момент первого создания B.

Обычный чистый профиль не редактируется этим маршрутом. Девять исходных
защищённых файлов должны остаться точными; допускаются только реальные
runtime journals трёх обычных запусков. Dirty dialog и recovery правок
проверены отдельным [ordinary dirty результатом](Studio-3187-20261220-OWNER-DIRTY-RESULT.md)
и не подменяют закрытие страницы. Предусмотрены четыре owned-window кадра:
план B, исходная Updates, Home A после Cancel ACK и Library B.

Workflow использует только `contents: read` и `actions: read`; получает те
же реальные исходные C/D artifacts, собирает только тестовый Setup, выполняет
Windows-маршрут и независимый Linux readback. Все исполняемые proof sources
замораживаются из конкретного опубликованного Git commit. На машине
контроллера не выполняются произвольные пользовательские проекты или
физические audio/MIDI/game действия.

## Выполненная ограниченная проверка

[Manifest подготовки](studio-3187-20261220-owner-page-abandon/manifest.json)
фиксирует девять собственных code paths и результаты:

- Rustfmt — PASS.
- Windows GNU metadata typecheck обычного helper и отдельного scheduler — PASS.
- Запрещённое сочетание scheduler с `current_native_proof` — ожидаемый compile error.
- Четыре чистых Rust-теста времени/состояния — PASS: удержание до release,
  точная граница двух секунд, повтор/старая generation, регресс часов.
- Reader self-test — PASS, 21 отрицательный случай. Ещё 13 мутаций предусмотрены
  для будущего фактического native receipt и пока не выдаются за исполненные.
- Python AST, обычная цепочка environment inheritance без private Studio
  override, YAML read-only permissions, исходные import/module paths — PASS.

Локальные typecheck используют compile-only test anchor; он не создаёт
пакетов, подписей или новых input pins. Windows executable здесь не запускался.
Нужен опубликованный workflow и его фактический artifact с точным source
readback; успешная локальная подготовка не заменяет этот этап.
