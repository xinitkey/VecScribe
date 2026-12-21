//! The window's own wording where it differs from the page (web/i18n.js, in `strings.rs`): lengths are told in the
//! unit chosen in the settings (`{u}`, `{gap}` and values filled by `units.rs`), and the arrows check moves 3 cm. In
//! millimetres the texts read as the page's, except that the Z speed names its unit.

/// Key, Russian, English; sorted by key. Each key is one of the page's.
#[rustfmt::skip]
pub static WORDING: &[(&str, &str, &str)] = &[
    ("drawFeed", "Письмо, {u}/мин", "Writing, {u}/min"),
    ("facts", "Штрихов: {strokes} · около {time}", "Strokes: {strokes} · about {time}"),
    ("indent", "Красная строка, мм", "Indent, mm"),
    ("jobHeld", "Пауза · {percent} %", "Held · {percent} %"),
    ("jobRunning", "{percent} % · {time} из ≈{estimate}", "{percent} % · {time} of ≈{estimate}"),
    ("restLeft", "Не дописан {name}: на бумаге {n} из {all} штрихов.", "Not finished: {name}, {n} of {all} strokes are on the paper."),
    ("simplify", "Упрощение, {u}", "Simplify, {u}"),
    ("step", "Шаг, {u}", "Step, {u}"),
    ("travelFeed", "Переезды, {u}/мин", "Travel, {u}/min"),
    ("travelX", "Ход по X, {u}", "X travel, {u}"),
    ("travelY", "Ход по Y, {u}", "Y travel, {u}"),
    ("wAgree", "Перо поднято, во все стороны от каретки свободно хотя бы {n}", "The pen is up and at least {n} is free on every side"),
    ("wArrowsHint", "Каждое нажатие двигает на {n}.", "Each press moves {n}."),
    ("wAxesDone", "Оси настроены: поле {size}, ноль стоит, угол {corner}.", "The axes are set up: area {size}, zero set, {corner} corner."),
    ("wFarHint", "Остановитесь за {gap} до упора, у самого края шагайте по {fine}. Загудело: СТОП.", "Stop {gap} before it hits the end; use {fine} steps near it. If it hums: STOP."),
    ("wField", "Измерено поле {size}", "Measured area {size}"),
    ("wHeight", "Вверх и вниз, {u}", "Top to bottom, {u}"),
    ("wMiddleRaw", "Каретка не двигается рукой? Подведите её кнопками, по {n}. Куда едет каждая, пока неизвестно.", "It does not move by hand? Use the buttons, {n} each. Nobody knows yet which way each one goes."),
    ("wMoving", "Каретка едет на {n}, смотрите куда…", "The carriage moves {n}, watch where…"),
    ("wPenLimit", "Дальше {n} нельзя. Опустите перо в держателе и начните заново.", "Not beyond {n}. Lower the pen in its holder and start again."),
    ("wTyped", "Сколько каретка проходит от угла до упора, в {units}? Вычтите {margin} на запас.", "How far does the carriage go from the corner to the stop, in {units}? Subtract {margin}."),
    ("wTypedBad", "Впишите оба числа, не меньше {n}", "Type both numbers, {n} or more"),
    ("wUp2", "Поднимите перо на {gap} над бумагой.", "Raise the pen {gap} above the paper."),
    ("wUpStuck", "Не поднимается рукой? Попробуйте кнопками, по {n}:", "It does not move by hand? Use the buttons, {n} each:"),
    ("wWay", "Теперь перо сдвинется на {n}. Смотрите, куда оно пойдёт.", "The pen will move by {n} now. Watch which way it goes."),
    ("wWayTry", "Сдвинуть на {n}", "Move {n}"),
    ("wWidth", "Вправо и влево, {u}", "Left to right, {u}"),
    ("zFeed", "Скорость Z, {u}/мин", "Z speed, {u}/min"),
];
