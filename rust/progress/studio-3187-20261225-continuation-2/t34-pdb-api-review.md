# Direct PDB: контракт API и проверка ABI

## Зафиксированный результат

Run `51772220958`, commit `43701ff8a42883fc9e3f259b604f364c971dda76`, завершил DbgHelp session и очистку кэша. Все девять запросов остались `unavailable / unmatched-symbols`; символы для 29 адресов не получены. Исходный артефакт не содержит значений `PdbUnmatched`, `DbgUnmatched` и загруженной GUID/age. Поэтому конкретный флаг и причина несовпадения пока неизвестны. Полная независимая проверка закреплена в [independent-native-readback](evidence/t34-symbol-first-native-independent.json) (SHA256 `8f0916132453eecd0a33de02f68126d239fd23e3dde102b818ba2f2424e68281`).

## Что подтверждают первичные источники

[SymLoadModuleExW](https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/nf-dbghelp-symloadmoduleexw) прямо допускает PDB в качестве загружаемого файла: для этого случая обязательны ненулевые адрес базы и размер модуля. `Data` является необязательным параметром. После загрузки предписано проверить сведения через `SymGetModuleInfo64`. Текущий вызов с точным PDB, сохранёнными base/size, `Data=NULL` и `Flags=0` соответствует этому общему контракту; само отсутствие `Data` ещё не является доказанной ошибкой.

[IMAGEHLP_MODULEW64](https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/ns-dbghelp-imagehlp_modulew64) различает несовпадение PDB и DBG. Описание не даёт исключения, которое разрешало бы игнорировать любой из этих флагов при прямой загрузке PDB. [SymSetOptions](https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/nf-dbghelp-symsetoptions) определяет `SYMOPT_EXACT_SYMBOLS` как отказ от несовпадающих PDB и экспортного замещения, а `LOAD_ANYTHING` отключает проверки соответствия. Менять эти условия на основании текущего артефакта нельзя.

[SymGetModuleInfoW64](https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/nf-dbghelp-symgetmoduleinfow64) требует корректный размер переданной структуры и предупреждает о зависимости от версии DbgHelp. Это делает проверку размера и смещений отдельным вопросом, а не доказательством конкретной семантики флагов.

## Независимая арифметическая проверка C/ctypes

Прочитан [первичный заголовок Microsoft win32metadata](https://github.com/microsoft/win32metadata/blob/main/generation/WinSDK/RecompiledIdlHeaders/um/DbgHelp.h), blob `1f23f54ff0ea6cb555149e926ba715425c06734f`. Из его деклараций собрана отдельная C-модель с фиксированными Windows типами и упаковкой 8. Компиляция и запуск в Linux подтвердили 97 размеров и смещений относительно ctypes из точного commit 437. Это проверка структуры данных; установленный Windows SDK/MSVC здесь не запускался.

| Проверяемый элемент | Байты |
| --- | ---: |
| Размер IMAGEHLP_MODULEW64 | 3264 |
| PdbSig70 / PdbAge | 3204 / 3220 |
| PdbUnmatched / DbgUnmatched | 3224 / 3228 |
| Размер массива CVData | 1560 |
| Размер SYMSRV_INDEX_INFOW | 1608 |
| Его guid / age | 1584 / 1604 |
| Размер SYMBOL_INFOW / смещение Name | 88 / 84 |

Подробный результат: [layout-review.json](evidence/t34-symbol-abi-model-review.json), SHA256 `fe771c82c4847c859f5ea4a0ba585401831adf2a17bca486bc8fb3724047bef8`. Подготовлен также `abi_native_sdk.c`, который включает реальные Windows заголовки и выводит размеры/смещения. Он не вызывает DbgHelp, не открывает процессы и не обращается к PDB. Его выполнение с установленным SDK остаётся отдельной возможной проверкой; модель Linux не выдаётся за такой результат.

## Следующий ограниченный шаг

Сначала нужен уже согласованный observation-only capture: реальные file-index GUID/age/hash/size, загруженные GUID/age/base/size/SymType, оба исходных BOOL и только базовые имена файлов. При несовпадении модуль должен остаться `unavailable`; поиск адресов и ослабление условий допуска не нужны.

В первичном SDK заголовке присутствует `DBHHEADER_PDBGUID=3` и структура `MODLOAD_PDBGUID_PDBAGE`, позволяющая выразить ожидаемые GUID и age через `MODLOAD_DATA`. Для x64 арифметические размеры равны 24 и 20 байтам соответственно. Это возможный следующий эксперимент с явным входом идентичности, если реальные наблюдения укажут на необходимость такого различения. Страница [MODLOAD_DATA](https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/ns-dbghelp-modload_data) описывает форматы 1 и 2, но не обещает поведение формата 3 при прямом PDB. Поэтому наличие декларации не доказывает, что этот маршрут устранит текущий отказ.

Такой эксперимент потребует отдельного разрешённого изменения harness: сохранения исходного результата, неизменных `EXACT_SYMBOLS`, GUID/age/file-index, `SymPdb`, путей, хешей и обоих mismatch guards, а также положительного и отрицательного контроля идентичности. Его нельзя называть исправлением до фактического результата. Продукт, target Studio и строгий T34 gate для этого повторно запускать не требуется.


Пути к доказательствам приведены к каталогу текущего журнала. Исходный текст API review сохранён отдельно в рабочей области: SHA256 `9f1f75026860f0bfeb132a6b2281fa509e8feea53a2bedd32c36f4d167555e36`.
