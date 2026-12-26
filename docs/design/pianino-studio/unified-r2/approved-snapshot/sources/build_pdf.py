#!/usr/bin/env python3
"""Build the review-only Pianino Studio R2 overview from the consolidated atlas.

Default input/output live in ../concept-r2-deliverables.  --draft-data-dir is
explicitly for a local layout preview before the final Controls.json exists.
The rejected R1 images are never searched or used.
"""
from __future__ import annotations

import argparse
import json
import math
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from xml.sax.saxutils import escape

from reportlab.lib import colors
from reportlab.lib.enums import TA_LEFT
from reportlab.lib.pagesizes import A4, landscape
from reportlab.lib.styles import ParagraphStyle
from reportlab.lib.utils import ImageReader
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.pdfgen import canvas
from reportlab.platypus import Paragraph


WORK = Path(__file__).resolve().parent
BASE = WORK.parent
DELIVERY = BASE / "concept-r2-deliverables"
STEM = "Pianino_Studio_UI_Concept_R2"
W, H = landscape(A4)
M = 39
CONTENT_W = W - 2 * M
TOP = H - 116
BOTTOM = 55
BG = colors.HexColor("#080D19")
PANEL = colors.HexColor("#101A2D")
PANEL2 = colors.HexColor("#142139")
LINE = colors.HexColor("#293953")
WHITE = colors.HexColor("#F4F6FC")
MUTED = colors.HexColor("#B2C2D8")
CYAN = colors.HexColor("#5AE7DE")
VIOLET = colors.HexColor("#B69AF5")
AMBER = colors.HexColor("#F4C879")
RED = colors.HexColor("#FF99A8")
NAV = ["Студия", "Обучение", "Каталог MIDI", "Каталог нот", "Импорт", "Аудио → MIDI", "Настройки", "Помощь"]
IMAGE_SPECS = [
    ("01-studio.png", "Студия. Три режима на главной", "S01", "Большая партитура и клавиатура Rust, плотная библиотека справа, компактная подписанная навигация. Полуавтоматический режим виден рядом с автоматическим и ручным."),
    ("02-learning.png", "Обучение. От оценки к повтору", "P01–P07", "Обучение — самостоятельный раздел: профиль, посильная партия, исполнение, разбор и повтор трудного места. Концепт показывает целевой опыт, а не результат приёмки."),
    ("03-assist.png", "Персональная помощь и адаптивный режим", "S01 · P02 · P06", "Ваша партия и сопровождение различимы. Профиль, потолок адаптации и предстоящая помощь показаны до старта. Полная персональная игровая связка остаётся явно отмеченной целью."),
    ("03-setup.png", "Подготовка к игре и вокалу", "G01–G05", "Окно, режим, вокал, выход, тест и отдельный запуск. Сохранение привязки композиции и профиля устройств различается."),
    ("04-catalog.png", "Каталоги и компактная библиотека", "L01–L08 · C01–C05", "Поиск, источники, карточка материала и общая очередь загрузки сохраняют понятные адреса. Открытие карточки ещё не означает импорт."),
    ("05-settings.png", "Настройки и действующие клавиши", "U01–U06 · N02", "Назначение клавиши видно вместе с контекстом. Устройство выбирается явно; несовместимое сочетание объясняется до запуска."),
    ("06-analysis.png", "Разбор и следующий полезный шаг", "P04–P05", "Личная попытка объясняет ошибки и предлагает повтор фрагмента. Учебный прогресс и фиксированный рекорд показаны отдельно."),
]


def register_fonts() -> str:
    root = BASE / "Pianino-Autoplay/Release3180/Overlay/files/Tower Unite Instrument Autoplayer/GUI/Assets/Fonts3180"
    candidates = [
        (root / "Manrope-Regular.ttf", root / "Manrope-Bold.ttf", root / "Manrope-SemiBold.ttf", "Manrope"),
        (Path("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"), Path("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"), Path("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"), "DejaVu Sans"),
    ]
    for regular, bold, semi, label in candidates:
        if all(p.is_file() for p in (regular, bold, semi)):
            for name, path in (("Body", regular), ("Bold", bold), ("Semi", semi)):
                pdfmetrics.registerFont(TTFont(name, str(path)))
            pdfmetrics.registerFontFamily("Body", normal="Body", bold="Bold", italic="Body", boldItalic="Bold")
            return label
    raise RuntimeError("Не найдены Manrope или DejaVu Sans с кириллицей.")


def paragraph(text: str, width: float, size: float = 11.4, color=WHITE, bold: bool = False, leading: float | None = None) -> tuple[Paragraph, float]:
    style = ParagraphStyle(
        "p", fontName="Bold" if bold else "Body", fontSize=size,
        leading=leading or size * 1.38, textColor=color, alignment=TA_LEFT,
        spaceBefore=0, spaceAfter=0, allowWidows=0, allowOrphans=0,
        splitLongWords=True,
    )
    value = escape(str(text)).replace("\n", "<br/>")
    p = Paragraph(value, style)
    _, height = p.wrap(width, H * 2)
    return p, height


class LayoutError(RuntimeError):
    pass


class Painter:
    def __init__(self, c: canvas.Canvas):
        self.c = c
        self.page = ""

    def text(self, text, x, y, width, size=11.4, color=WHITE, bold=False, max_h=None):
        p, h = paragraph(text, width, size, color, bold)
        if max_h is not None and h > max_h + .1:
            raise LayoutError(f"{self.page}: текст не помещается ({h:.1f} > {max_h:.1f}): {str(text)[:100]}")
        p.drawOn(self.c, x, y - h)
        return y - h

    def fit_text(self, text, x, y, width, max_h, size=11.4, minimum=10.0, color=WHITE, bold=False):
        current = size
        while current >= minimum - .01:
            _, height = paragraph(text, width, current, color, bold)
            if height <= max_h + .1:
                return self.text(text, x, y, width, current, color, bold, max_h)
            current -= .2
        raise LayoutError(f"{self.page}: текст слишком длинный для блока: {str(text)[:120]}")

    def panel(self, x, y, width, height, fill=PANEL, border=LINE):
        self.c.setFillColor(fill)
        self.c.setStrokeColor(border)
        self.c.setLineWidth(.7)
        self.c.roundRect(x, y - height, width, height, 10, stroke=1, fill=1)

    def tag(self, text, x, y, width=None, color=CYAN):
        width = width or pdfmetrics.stringWidth(text, "Semi", 9.1) + 22
        self.c.setFillColor(PANEL2)
        self.c.setStrokeColor(color)
        self.c.setLineWidth(.5)
        self.c.roundRect(x, y - 23, width, 23, 6, stroke=1, fill=1)
        self.text(text, x + 11, y - 4.5, width - 18, 9.1, color, max_h=15)
        return width

    def block(self, title, body, x, y, width, height, eyebrow=None, accent=CYAN, size=11.4):
        self.panel(x, y, width, height)
        self.c.setFillColor(accent)
        self.c.roundRect(x, y - height, 3, height, 1.5, fill=1, stroke=0)
        cursor = y - 17
        if eyebrow:
            cursor = self.text(eyebrow, x + 18, cursor, width - 36, 8.6, accent, True) - 7
        cursor = self.text(title, x + 18, cursor, width - 36, 14, WHITE, True) - 10
        self.fit_text(body, x + 18, cursor, width - 36, cursor - (y - height + 17), size, 10.2, MUTED)

    def bullets(self, items, x, y, width, size=11.2, gap=10, color=MUTED, floor=BOTTOM):
        for item in items:
            p, h = paragraph(item, width - 17, size, color)
            if y - h < floor:
                raise LayoutError(f"{self.page}: список выходит за нижний край")
            self.c.setFillColor(CYAN)
            self.c.circle(x + 3, y - 6.5, 2, fill=1, stroke=0)
            p.drawOn(self.c, x + 17, y - h)
            y -= h + gap
        return y

    def note(self, title, body, y=103, height=49, color=AMBER):
        self.panel(M, y, CONTENT_W, height, PANEL2, color)
        self.text(title, M + 14, y - 9, 132, 9.5, color, True)
        self.fit_text(body, M + 154, y - 9, CONTENT_W - 170, height - 17, 10.4, 9.5, MUTED)


def normalise_list(value: Any, key="actions") -> list:
    if isinstance(value, list):
        return value
    if isinstance(value, dict):
        if isinstance(value.get(key), list):
            return value[key]
        return list(value.values()) if value and all(isinstance(v, dict) for v in value.values()) else []
    return []


def read_data(args) -> tuple[dict, str]:
    if args.draft_data_dir:
        directory = Path(args.draft_data_dir)
        screens = []
        for name in ("root-screens.json", "library-catalog-screens.json", "editor-practice-screens.json"):
            screens.extend(json.loads((directory / name).read_text(encoding="utf-8")))
        data = {
            "meta": {"status": "На согласовании", "revision": "R2", "date": "26 декабря 2026", "preview": True},
            "screens": screens,
            "shortcuts": json.loads((directory / "shortcut-actions.json").read_text(encoding="utf-8")),
            "library_actions": json.loads((directory / "library-actions.json").read_text(encoding="utf-8")),
        }
        source = "Локальная проверка вёрстки по рабочим JSON"
    else:
        path = Path(args.controls)
        if not path.is_file():
            raise RuntimeError(f"Нет итогового Controls.json: {path}. Для локального прогона используйте --draft-data-dir.")
        data = json.loads(path.read_text(encoding="utf-8"))
        source = path.name
    if not isinstance(data, dict):
        raise RuntimeError("Итоговый JSON должен содержать объект {meta, screens, shortcuts, library_actions, ...}.")
    meta = data.setdefault("meta", {})
    meta.setdefault("status", "На согласовании")
    if not str(meta["status"]).startswith("На согласовании") or meta.get("approval", {}).get("approved") is True:
        raise RuntimeError("Этот обзор предназначен только для неутверждённого концепта на согласовании.")
    data["screens"] = normalise_list(data.get("screens"), "screens")
    ids = [s.get("id") for s in data["screens"]]
    if len(ids) != args.expected_screens or len(set(ids)) != len(ids):
        raise RuntimeError(f"Ожидалось {args.expected_screens} уникальных экранов, получено {len(ids)} / {len(set(ids))}.")
    for item in data["screens"]:
        if not item.get("title") or not item.get("section"):
            raise RuntimeError(f"Неполная карточка экрана {item.get('id')}")
    return data, source


@dataclass
class Page:
    kind: str
    title: str
    kicker: str
    data: Any = None


def make_pages(data, images_dir: Path, allow_missing: bool, max_images: int = 6) -> list[Page]:
    for filename, *_ in IMAGE_SPECS[:2]:
        if not (images_dir / filename).is_file() and not allow_missing:
            raise RuntimeError(f"Нет обязательного нового R2-изображения: {images_dir / filename}")
    pages = [Page("cover", "Pianino Studio", "КОНЦЕПТ ИНТЕРФЕЙСА · R2"), Page("synthesis", "Синтез, который видно с первого экрана", "НАПРАВЛЕНИЕ ДИЗАЙНА")]
    image_count = 0
    for filename, title, ids, caption in IMAGE_SPECS:
        path = images_dir / filename
        if filename == "03-setup.png" and not path.is_file():
            path = images_dir / "04-setup.png"
        if path.is_file() and image_count < max_images:
            pages.append(Page("image", title, "НОВЫЙ ВИЗУАЛ R2", (path, ids, caption)))
            image_count += 1
    pages.extend([
        Page("modes", "Три режима — на главной", "S01 · E04 · P01–P03"),
        Page("personal", "Полуавтоматически: ваша партия и помощь", "S01 · P02 · P06"),
        Page("learning", "Обучение — замкнутый полезный цикл", "P01–P07"),
        Page("learning_map", "Весь путь обучения в семи экранах", "ОТ ПРОФИЛЯ ДО СРАВНИМОГО ПРОГРЕССА"),
        Page("ia", "Восемь разделов, устойчивые адреса", "ИНФОРМАЦИОННАЯ АРХИТЕКТУРА"),
    ])
    rank = {name: n for n, name in enumerate(NAV + ["Общие"])}
    ordered = sorted(data["screens"], key=lambda s: (rank.get(s["section"], 99), s["id"]))
    for n in range(0, len(ordered), 19):
        pages.append(Page("registry", f"Карта {len(ordered)} экранов · {n // 19 + 1}", "ПОЛНЫЙ НАБОР ID · БЕЗ СОКРАЩЕНИЯ НАЗВАНИЙ", ordered[n:n + 19]))
    pages.extend([
        Page("composition_menu", "Действия с композицией", "L02 · СТАРЫЕ КОМАНДЫ В НОВОЙ ОБОЛОЧКЕ"),
        Page("library_menu", "Библиотека: команды по смыслу", "L01 · L03–L08"),
        Page("combinations", "Игра × вокал: четыре явных сценария", "G01–G04 · ПОДГОТОВКА P09"),
        Page("preparation", "Подготовка ещё не запускает выступление", "G01–G05"),
        Page("keys", "Клавиша всегда имеет контекст", "U02 · G03 · G04"),
        Page("data", "Музыка и данные остаются понятными", "L01–L08 · C01–C05 · I01–I02"),
        Page("states", "Состояния, компактность и доступность", "S02 · U03 · D01 · D03"),
        Page("approval", "Что согласуем — и что будет дальше", "СТАТУС: НА СОГЛАСОВАНИИ"),
        Page("contents", "Обзор и полный реестр работают вместе", "СОСТАВ КОНЦЕПТА R2"),
    ])
    if not 16 <= len(pages) <= 28:
        raise RuntimeError(f"Обзор вышел за диапазон 16–28 страниц: {len(pages)}")
    return pages


def header(p: Painter, page: Page, number: int, total: int, meta):
    c = p.c
    c.setFillColor(BG)
    c.rect(0, 0, W, H, fill=1, stroke=0)
    c.setStrokeColor(CYAN)
    c.setLineWidth(1.3)
    c.line(M, H - 28, M + 134, H - 28)
    c.setStrokeColor(VIOLET)
    c.line(M + 138, H - 28, M + 201, H - 28)
    p.text(page.kicker, M, H - 40, CONTENT_W - 153, 8.9, CYAN, True)
    p.text("НА СОГЛАСОВАНИИ", W - M - 145, H - 40, 145, 8.5, AMBER, True)
    if page.kind != "cover":
        p.fit_text(page.title, M, H - 66, CONTENT_W, 40, 23, 20, WHITE, True)
    c.setStrokeColor(LINE)
    c.setLineWidth(.6)
    c.line(M, 39, W - M, 39)
    footer = "Pianino Studio · R2 · концепт, не выпуск"
    if meta.get("preview"):
        footer += " · проверка вёрстки"
    p.text(footer, M, 29, CONTENT_W - 92, 8, MUTED)
    p.text(f"{number:02d} / {total:02d}", W - M - 70, 29, 70, 8.5, CYAN, True)


def two_columns(p, cards, y=TOP, height=155, gap=18):
    width = (CONTENT_W - gap) / 2
    for index, (title, body, eyebrow, accent) in enumerate(cards):
        p.block(title, body, M + (index % 2) * (width + gap), y - (index // 2) * (height + 15), width, height, eyebrow, accent)


def menu_panel(p, title, labels, x, y, width, max_height, accent=CYAN, size=11.2):
    label_width = width - 36
    heights = [paragraph(label, label_width - 10, size)[1] + 12 for label in labels]
    actual = 54 + sum(heights) + 6
    if actual > max_height:
        raise LayoutError(f"{p.page}: меню «{title}» не помещается: {actual:.1f}")
    p.panel(x, y, width, actual, PANEL, accent)
    p.text(title, x + 16, y - 15, label_width, 12.4, accent, True)
    cursor = y - 49
    for label, row_h in zip(labels, heights):
        color = RED if label.startswith(("Убрать из", "Удалить", "Очистить")) else WHITE
        p.text(label, x + 18, cursor, label_width - 8, size, color)
        cursor -= row_h
    return y - actual


def render_body(p: Painter, page: Page, data, source, font_label):
    kind = page.kind
    c = p.c
    screens = {s["id"]: s for s in data["screens"]}
    if kind == "cover":
        p.text("Pianino\nStudio", M, H - 113, 460, 47, WHITE, True)
        p.text("Единый интерфейс\nдля исполнения и обучения", M + 3, H - 270, 440, 23, MUTED)
        p.tag("R2", M, 155, 52, CYAN)
        p.tag("Три режима", M + 63, 155, 113, VIOLET)
        p.tag("Восемь разделов", M + 187, 155, 147, CYAN)
        p.tag(f"{len(data['screens'])} экранов", M + 345, 155, 119, VIOLET)
        p.block("Новый синтез", "Каркас и масштаб рабочей области — от Rust. Понятные адреса функций — от старого выпуска. Полуавтоматическая помощь и обучение видны сразу.", W - M - 254, H - 126, 254, 197, "ПРЕДЛОЖЕНИЕ ДЛЯ ОБСУЖДЕНИЯ", CYAN, 12)
        p.text("На согласовании. Не утверждено и не опубликовано.\nR2 заменяет первые три отклонённых визуала; они в обзор не включены.", M, 111, CONTENT_W, 11.4, AMBER)
        return
    if kind == "synthesis":
        two_columns(p, [
            ("От старого выпуска", "Подписанная навигация. Понятные действия с музыкой, каталоги и импорт. Выбор места исполнения. Сохранённые подменю библиотеки, очереди, подборок и резервной копии.", "ЯСНОСТЬ И ПОЛНОТА", CYAN),
            ("От Rust", "Общая шапка и логотип. Крупный piano roll и постоянная клавиатура. Плотный список справа. Рабочие переходы к подготовке, адаптации, нотам и версиям.", "ХАРАКТЕР И РАБОЧЕЕ ПРОСТРАНСТВО", VIOLET),
            ("Главное изменение R2", "Три режима видны на главной: Автоматически, Полуавтоматически, Вручную. В полуавтоматическом режиме видно, что играет человек, чем помогает программа и какой профиль используется.", "НЕПОСРЕДСТВЕННО НА ГЛАВНОЙ", CYAN),
            ("Обучение — отдельный маршрут", "Оценка навыков → посильное упражнение → исполнение → конкретный разбор → повтор трудного места. История обучения и фиксированный рекорд имеют разные правила.", "ВТОРОЙ ПУНКТ НАВИГАЦИИ", VIOLET),
        ], height=163)
        p.note("Что не переносим", "Массивную старую компоновку и скрытые режимы. Старые изображения служат источником команд, а не готовой внешностью R2.", y=102, height=47)
        return
    if kind == "image":
        path, ids, caption = page.data
        image = ImageReader(str(path))
        iw, ih = image.getSize()
        box_x, box_y, box_w, box_h = M, TOP - 4, CONTENT_W, 340
        ratio = min(box_w / iw, box_h / ih)
        rw, rh = iw * ratio, ih * ratio
        p.panel(box_x - 1, box_y + 1, box_w + 2, box_h + 2, PANEL, LINE)
        c.drawImage(image, box_x + (box_w-rw)/2, box_y-box_h+(box_h-rh)/2, rw, rh, preserveAspectRatio=True, mask="auto")
        p.text(ids, M, 118, 147, 9.2, CYAN, True)
        p.fit_text(caption, M + 153, 118, CONTENT_W - 153, 57, 11, 10.2, MUTED)
        return
    if kind == "modes":
        gap=14; width=(CONTENT_W-2*gap)/3
        cards=[
            ("Автоматически", "Программа исполняет выбранную партию. Пользователь заранее выбирает место, окно, звук и условия запуска.", "ПАРТИЮ ВЕДЁТ ПРОГРАММА", CYAN),
            ("Полуавтоматически", "Человек играет назначенные ноты; программа ведёт сопровождение. Видны профиль, доля помощи и фиксированный либо адаптивный план.", "ПАРТИЮ ДЕЛИМ ЯВНО", VIOLET),
            ("Вручную", "Пользователь исполняет партию по подсказкам. Режим ожидания, пошаговая репетиция и игровые условия объясняются в своём контексте.", "ИСПОЛНЕНИЕ ПОЛЬЗОВАТЕЛЯ", CYAN),
        ]
        for i,(title,body,eyebrow,accent) in enumerate(cards): p.block(title,body,M+i*(width+gap),TOP,width,226,eyebrow,accent,12)
        p.bullets(["«Где играть» — отдельный выбор: на компьютере или в выбранном игровом окне.", "Адаптация для раскладки меняет подготовленную копию партии; она не становится ещё одним скрытым режимом исполнения.", "Видимый транспорт показывает действие и клавишу выбранного сценария. Независимые движки не сливаются молча."],M,TOP-248,CONTENT_W,11.6,gap=12)
        return
    if kind == "personal":
        two_columns(p,[
            ("Профиль возможностей", "Скорость атак, повторы, переходы, удерживаемые клавиши, проверенные аккорды и поправка ритма. Базовый профиль доступен без обязательного прохождения теста.", "1 · ПОНЯТНЫЙ ИСХОДНЫЙ УРОВЕНЬ", CYAN),
            ("План вашей партии", "До старта видны ваши ноты и помощь программы. У каждой атаки один владелец: сопровождение не дублирует ноты человека и не исправляет промах запоздалой нотой.", "2 · ЯВНОЕ РАСПРЕДЕЛЕНИЕ", VIOLET),
            ("Адаптация будущих фраз", "Пять фиксированных уровней сохраняют план. Шестой, адаптивный, меняет будущую помощь после пригодных для оценки фраз и не поднимается выше выбранного потолка.", "3 · ПРЕДСКАЗУЕМАЯ ПОМОЩЬ", CYAN),
            ("После попытки", "Показать конкретные ошибки и предложить посильный повтор. Уже показанные ноты, темп и исходный документ не меняются. Новый уровень принимается отдельно.", "4 · ПОЛЕЗНЫЙ СЛЕДУЮЩИЙ ШАГ", VIOLET),
        ], height=154)
        p.note("Граница C4", "Измеренный Skill подключён к фиксированному Virtual Piano; общий адаптивный планировщик использует базовый профиль. Их полная персональная игровая связка — цель концепта, ещё не доказанная готовность.",y=121,height=65)
        return
    if kind == "learning":
        steps=[("01", "Оценить", "Профиль и ритм", "P06"),("02","Подобрать","Посильная партия","P02"),("03","Сыграть","Фрагмент и помощь","P03 / P07"),("04","Разобрать","Конкретная ошибка","P04"),("05","Повторить","Сравнимая попытка","P03 / P05")]
        gap=11; width=(CONTENT_W-gap*4)/5
        for i,(n,title,body,ids) in enumerate(steps):
            x=M+i*(width+gap)
            p.block(title,body+"\n\n"+ids,x,TOP,width,169,n,VIOLET if i%2 else CYAN,11.1)
        p.block("Личная цель", "Например: освоить выбранный фрагмент с устойчивым ритмом. Цель связана с текущей партией или прежним разбором; она не превращает случайный процент помощи в оценку навыка.",M,TOP-190,(CONTENT_W-18)/2,160,"ЧТО ПОНИМАЕТ НОВИЧОК",CYAN)
        p.block("Честный прогресс", "Сравниваются совместимые попытки той же партии и темпа. Учебный прогресс отдельно от рекорда; реакция адаптивной помощи не объявляется новым измеренным профилем.",M+(CONTENT_W+18)/2,TOP-190,(CONTENT_W-18)/2,160,"ЧТО МОЖНО СРАВНИВАТЬ",VIOLET)
        p.note("Всегда виден выход", "Из обучения можно вернуться в Студию, выбрать ручной режим или локальное прослушивание. Этот переход сам не запускает игровое выступление.",y=105,height=50)
        return
    if kind == "learning_map":
        items=[("P01","Вход в обучение","Цель, профиль, упражнение и следующий шаг."),("P02","Профиль и помощь","Ваша партия, сопровождение, сложность и потолок адаптации."),("P03","Тренировка фрагмента","Участок, рука, темп, повтор и контроль результата."),("P04","Результат и разбор","Что получилось, где ошибка и что повторить."),("P05","История и рекорды","Сохранённые разборы и сравнимый личный прогресс."),("P06","Ритм и навыки","Калибровка, тест и явное принятие профиля."),("P07","MIDI-репетиция","Выбор входа, проверка клавиатуры и запись дубля.")]
        y=TOP
        for code,title,body in items:
            p.tag(code,M,y-2,53,CYAN)
            p.text(title,M+68,y,225,12.2,WHITE,True)
            p.text(body,M+300,y,CONTENT_W-300,11.1,MUTED)
            y-=50
        p.note("Две разные механики", "Адаптивная помощь меняет будущий состав партии при неизменном темпе. Лестница скорости повышает темп при фиксированном составе.",y=108,height=53)
        return
    if kind == "ia":
        descriptions={"Студия":"Композиция, три режима, Моя музыка, ноты, подготовка, адаптация и версии.","Обучение":"Навыки → партия → упражнение → разбор → повтор; MIDI-репетиция.","Каталог MIDI":"Источники, Online Sequencer, карточка материала и общая загрузка.","Каталог нот":"Virtual Piano, прежний текст, источники и та же очередь загрузки.","Импорт":"Открыть/добавить файлы; перенести прежние данные в отдельную копию.","Аудио → MIDI":"Очередь распознавания, параметры, модели, результат и экспорт.","Настройки":"Звук, клавиши, внешний вид, подготовка, уведомления, данные, обновления.","Помощь":"Первые шаги, действующие клавиши, ограничения, диагностика и отчёт."}
        gap=18; width=(CONTENT_W-gap)/2
        for i,name in enumerate(NAV):
            x = M+(i%2)*(width+gap)
            y = TOP-(i//2)*91
            p.panel(x,y,width,80)
            p.text(f"0{i+1}  {name}",x+14,y-11,width-28,12.3,CYAN if i%2==0 else VIOLET,True)
            p.fit_text(descriptions[name],x+14,y-35,width-28,36,10.3,9.7,MUTED)
        p.note("Общие окна", "Уведомления, поиск команд, подтверждения и восстановление встроены в эти маршруты. «Моя музыка» — внутри Студии; девятый пункт меню не появляется.",y=105,height=50)
        return
    if kind == "registry":
        width=(CONTENT_W-22)/2
        for col,items in enumerate((page.data[:10],page.data[10:])):
            y=TOP
            for s in items:
                x=M+col*(width+22)
                _, th=paragraph(s["title"],width-94,10.7)
                rh=max(33,th+14)
                if y-rh < BOTTOM+10: raise LayoutError(f"Реестр: не поместился {s['id']}")
                p.panel(x,y,width,rh-1,PANEL,LINE)
                p.text(s["id"],x+10,y-7,62,10.6,CYAN,True)
                p.fit_text(s["section"],x+10,y-20,65,rh-21,7.6,7.2,MUTED)
                p.text(s["title"],x+82,y-7,width-94,10.7,WHITE)
                y-=rh+4
        return
    if kind == "composition_menu":
        gap=15; width=(CONTENT_W-gap*2)/3
        menu_panel(p,"Композиция",["Открыть в Студии","Обновить и открыть","Прослушать","Игра и MP3  →","Очередь прослушивания  →","В избранное","Изменить  →","Найти исходный файл…","Убрать из моей музыки…"],M,TOP,width,355)
        menu_panel(p,"Изменить",["Переименовать…","Нумерованные названия…","Теги  →","Перенести в подборку…","Отметка «Проверено»","Обложка…","Переместить выше / ниже","Сведения…"],M+width+gap,TOP,width,355,VIOLET)
        menu_panel(p,"Очередь",["Играть следующими","Добавить в конец","Убрать из очереди","Открыть очередь"],M+2*(width+gap),TOP,width,250)
        menu_panel(p,"Теги",["Добавить…","Убрать…","Заменить…"],M+2*(width+gap),TOP-198,width,172,VIOLET)
        p.note("Область действия", "Команда относится к выбранной записи или группе. Удаление из библиотеки не удаляет исходный файл; открытие не запускает исполнение автоматически.",y=105,height=50)
        return
    if kind == "library_menu":
        gap=15; width=(CONTENT_W-gap*2)/3
        menu_panel(p,"Моя музыка",["Добавить музыку  →","Подборки  →","Сортировка  →","Очередь прослушивания  →","Сохранённое  →","Экспорт и копия  →","Импорт библиотеки  →","Выделение и поиск  →","Одинаковые партии…","Вернуть удалённое","Очистить показанный список…"],M,TOP,width,374,size=10.5)
        menu_panel(p,"Подборки",["Новая пустая…","Показанные → новая подборка…","Открыть / переименовать…","Удалить подборку…","Добавить выделенные…","Добавить показанные…","Перенести между подборками…","Исключить из подборки","Вернуть исключение / перенос"],M+width+gap,TOP,width,374,VIOLET,size=10.5)
        menu_panel(p,"Экспорт и перенос",["Экспорт показанных…","Полная копия библиотеки…","Импорт ZIP…","Последний отчёт импорта…","Повторить незавершённое"],M+2*(width+gap),TOP,width,263,size=10.6)
        menu_panel(p,"Сохранённое",["Корзина","Сохранённая очередь"],M+2*(width+gap),TOP-254,width,123,VIOLET,size=10.6)
        p.note("В обзоре — структура", "Короткие подписи здесь объясняют группы. Полные команды, условия доступности, подтверждения и источники сохранены в HTML / JSON / Markdown.",y=102,height=47)
        return
    if kind == "combinations":
        two_columns(p,[
            ("Автоматически · без вокала", "Программа исполняет партию. Голос и автоматическая посадка не включаются. Не наследовать вокальный запуск лишь потому, что раньше использовался MP3.", "1 / 4", CYAN),
            ("Автоматически · с вокалом", "Выбраны файл, смещение, выход и голосовая клавиша. Согласованный маршрут запуска синхронизирует MIDI и вокал после подготовки.", "2 / 4", VIOLET),
            ("Вручную · без вокала", "Пользователь играет по подсказкам. В текущем маршруте C4 ожидается полный аккорд. Голос и вокальный выход не включаются.", "3 / 4", CYAN),
            ("Вручную · с вокалом", "Явно выбран вариант: «Непрерывный вокал» или «Ожидать полный аккорд». До старта понятно, как вокал связан с ручным исполнением и когда партия ждёт пользователя.", "4 / 4", VIOLET),
        ],height=158)
        p.note("Полуавтоматический", "Третий главный режим имеет собственный персональный сценарий. Эта таблица сохраняет четыре обязательных сочетания P09 и не выдаёт целевую игровую связку Assist за уже принятую.",y=112,height=57)
        return
    if kind == "preparation":
        rows=[("G01","Окно и режим","Выбрать конкретное игровое окно и способ исполнения."),("G02 / G05","Вокал","Привязать MP3/WAV, проверить волну, смещение и библиотеку вокала."),("G03","Выход и тест","Выбрать фактический выход, локальный монитор и голосовую клавишу."),("G04","Подготовить","Проверить условия и подготовить ресурсы; ещё не начинать исполнение."),("G04","Начать выступление","Отдельно запустить готовый выбранный сценарий.")]
        y=TOP
        for code,title,body in rows:
            p.tag(code,M,y,94,CYAN)
            p.text(title,M+110,y-1,178,12.1,WHITE,True)
            p.text(body,M+298,y-1,CONTENT_W-298,11.2,MUTED)
            y-=63
        p.note("Два сохранения", "«Сохранить привязку» относится к файлу, сдвигу и композиции. «Сохранить профиль» — к устройствам и управлению. Оба состояния несохранённости видны отдельно.",y=125,height=65)
        return
    if kind == "keys":
        two_columns(p,[
            ("Обычная Студия", "F2 — начать\nF3 — пауза / продолжить\nF4 — стоп\n\nЭто три назначения нового обычного профиля. Сохранённый профиль пользователя имеет приоритет.","ПРОФИЛЬ STUDIO",CYAN),
            ("Выступление с левым Alt", "F2 — старт\nF3 — пауза\nF6 — стоп выступления P09\n\nЛевый Alt — голосовая клавиша. Нельзя сочетать его удержание с остановкой через Alt+F4.","ОТДЕЛЬНЫЙ ПРОФИЛЬ P09",VIOLET),
        ],height=237)
        p.bullets(["Общую Studio F4 нельзя молча заменить F6. В интерфейсе показывается активное назначение именно текущего транспорта.","Голосовая клавиша, MIDI-вход, MIDI-выход и аудиовыход — разные настройки. CABLE Input — выход приложения; CABLE Output — выбранный микрофон игры, если используется такой маршрут.","В полном реестре — 73 назначаемых действия. Рекомендованные расширенные сочетания не считаются уже назначенными; Ctrl+K — отдельный навигационный вход, когда свободен."],M,TOP-260,CONTENT_W,10.9,gap=10)
        return
    if kind == "data":
        two_columns(p,[
            ("Библиотека", "Компактный список на главной и полный экран L01. Двойной щелчок открывает без автозапуска. Подборки, теги, обложка и исходный файл имеют отдельные команды.","L01–L06",CYAN),
            ("Сохранение и восстановление", "Корзина и сохранённая очередь — L07. Замена очереди подтверждается после плана. ZIP показывает состав, совпадения, частичный результат и повтор незавершённого.","L07–L08 · I02",VIOLET),
            ("Каталоги", "Встроенный поиск — Online Sequencer и Virtual Piano; остальные источники представлены карточками. PDF — внешний материал для чтения, не обещанный импорт нот.","C01–C03",CYAN),
            ("Разные очереди", "Прослушивание, загрузка материалов и распознавание аудио — разные процессы. Общая загрузка обоих каталогов продолжается при закрытой панели; после перезапуска возобновляется явно.","L05 · C04 · R02",VIOLET),
        ],height=166)
        p.note("Браузер C05", "Открытый URL ещё не прочитанная композиция. Вход выполняет владелец; передача в каталог доступна после фактического чтения поддержанной страницы.",y=100,height=45)
        return
    if kind == "states":
        two_columns(p,[
            ("Различимые состояния", "Пустая библиотека; ничего не найдено; источник пропал; файл изменился; задача выполняется; пауза; ожидание ноты; завершение; частичная ошибка. Цвет сопровождается словом и действием.","ОБРАТНАЯ СВЯЗЬ",CYAN),
            ("Следующий шаг рядом", "«Выберите окно» рядом с выбором окна. «Найти файл» у потерянного источника. «Нужен тест» уточняет какой именно тест и где его пройти; обычный старт не становится обязательным экзаменом.","ПОНЯТНО НОВИЧКУ",VIOLET),
            ("Компактность без потери функций", "Большая партитура и клавиатура остаются главными. Список справа плотный. Подписанное левое меню компактно. При уменьшении окна действия не уходят за край, а длинное название раскрывается.","1920 → 1366 И МАСШТАБ ТЕКСТА",CYAN),
            ("Доступность и движение", "Фокус клавиатуры виден. Состояния узнаются без цвета. Уменьшение анимации сохраняет смысл «Играет». Размер текста и DPI не должны прятать старт, стоп и подтверждение.","U03 · U02",VIOLET),
        ],height=164)
        p.note("Не выдумывать готовность", "Визуальная проверка документа не доказывает работу приложения, реальной игры, MP3-маршрута или полного персонального адаптивного режима.",y=103,height=48)
        return
    if kind == "approval":
        two_columns(p,[
            ("Согласуем сейчас", "Внешность R2, три видимых режима, маршрут обучения, восемь разделов, расположение функций, названия и поведение состояний. Замечания привязываются к ID экрана.","ДИЗАЙН",CYAN),
            ("Граница готовности", "Концепт — описание конечного опыта. Неполная связка измеренного навыка и адаптивного игрового планировщика остаётся явно отмеченной задачей, а не скрытым утверждением о C4.","ЧЕСТНАЯ ГРАНИЦА",AMBER),
            ("После утверждения", "Зафиксировать принятую редакцию, затем сохранить её в репозитории по разрешённому пользователем порядку. Реализацию вести блоками с проверкой маршрутов и сохранением всех команд.","СЛЕДУЮЩИЙ ЭТАП",VIOLET),
            ("Перед ручным тестом", "Проверить настоящий интерфейс, контексты транспорта, локальное обучение, игровые условия и состояния отказа. Приёмка остаётся фактической проверкой, а не отметкой на макете.","ПРОВЕРКА ПРОДУКТА",CYAN),
        ],height=161)
        p.note("Текущий статус", "На согласовании · не утверждено · не опубликовано. Создание этого PDF не меняет код, настройки, репозиторий и результаты ручной приёмки.",y=109,height=54)
        return
    if kind == "contents":
        shortcut_count=len(normalise_list(data.get("shortcuts")))
        library_count=len(normalise_list(data.get("library_actions")))
        two_columns(p,[
            ("Этот PDF", "Визуальное направление, сценарии, крупные меню, карта всех экранов, контексты клавиш и решения для согласования. Удобен для последовательного просмотра.","ОБЗОР",CYAN),
            ("Интерактивный HTML", "Экранные карточки, переходы, все поля и вложенные действия. Позволяет изучить конкретный путь без сотен страниц обзорного документа.","АТЛАС УПРАВЛЕНИЯ",VIOLET),
            ("JSON и текстовая спецификация", f"{len(data['screens'])} экранов с ID. Реестр назначаемых действий: {shortcut_count or 'см. JSON'}. Сохранённый набор библиотечных команд: {library_count or 'см. JSON'}. Условия, подтверждения и источники остаются в полном реестре.","ПОЛНОТА",CYAN),
            ("Как оставить замечание", "Укажите ID экрана, действие и ожидаемый результат. Например: «P02 — неясно, какие ноты мои» или «L03 — резервную копию трудно найти». Это точнее общей оценки цвета или впечатления.","ОБРАТНАЯ СВЯЗЬ",VIOLET),
        ],height=156)
        p.text("Основа: предоставленные владельцем интерфейсы, локальный инвентарь Rust и полный реестр концепта.\nРисунки показывают направление; точные названия, условия и ограничения закреплены в реестре.\nВнешние музыкальные материалы для обзора не загружались. Шрифт: "+font_label+".\nИсточник данных: "+source,M,TOP-335,CONTENT_W,9.6,MUTED)
        return
    raise RuntimeError(f"Неизвестный тип страницы {kind}")


def build(args):
    data, source = read_data(args)
    font_label = register_fonts()
    images_dir = Path(args.images_dir)
    pages = make_pages(data, images_dir, args.allow_missing_images, args.max_images)
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    temporary = output.with_name(output.stem + ".building.pdf")
    c = canvas.Canvas(str(temporary), pagesize=(W,H), pageCompression=1)
    c.setTitle("Pianino Studio — единый концепт интерфейса R2")
    c.setAuthor("Pianino Studio · концепт для согласования")
    c.setSubject("На согласовании. Не утверждено и не опубликовано. Обзор интерфейса, обучения и сценариев.")
    p = Painter(c)
    try:
        for number,page in enumerate(pages,1):
            p.page=f"Страница {number}: {page.title}"
            c.bookmarkPage(f"page-{number}")
            c.addOutlineEntry(page.title,f"page-{number}",0,False)
            header(p,page,number,len(pages),data["meta"])
            render_body(p,page,data,source,font_label)
            c.showPage()
        c.save()
        temporary.replace(output)
    except Exception:
        temporary.unlink(missing_ok=True)
        raise
    print(json.dumps({"output":str(output),"pages":len(pages),"screens":len(data["screens"]),"images":sum(p.kind=="image" for p in pages),"font":font_label,"status":data["meta"]["status"]},ensure_ascii=False))


def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--controls",default=str(DELIVERY/(STEM+"_Controls.json")))
    ap.add_argument("--output",default=str(DELIVERY/(STEM+"_RU.pdf")))
    ap.add_argument("--images-dir",default=str(DELIVERY/"images"))
    ap.add_argument("--expected-screens",type=int,default=57)
    ap.add_argument("--max-images",type=int,choices=range(2,7),default=6,help="Включить до 2–6 новых изображений; приоритет: Студия, Обучение, Assist, Подготовка, Каталог, Настройки, Разбор")
    ap.add_argument("--draft-data-dir",help="Явный локальный источник рабочих JSON для проверки вёрстки")
    ap.add_argument("--allow-missing-images",action="store_true",help="Только для локальной проверки вёрстки без двух обязательных новых изображений")
    args=ap.parse_args()
    try:
        build(args)
    except Exception as error:
        print(f"Ошибка сборки обзорного PDF: {error}",file=sys.stderr)
        return 1
    return 0


if __name__=="__main__":
    raise SystemExit(main())
