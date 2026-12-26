// Qt Widgets backend for NeoLOVE Native projects on Linux.
//
// build.rs compiles this file into a small shared library that the engine
// embeds and loads with dlopen only when a Native project runs, so the engine
// itself never depends on Qt. Every entry point is a plain C function; control
// ids and property/event codes match src/native_app/mod.rs.

#include <QApplication>
#include <QCheckBox>
#include <QContextMenuEvent>
#include <QCursor>
#include <QDateEdit>
#include <QColorDialog>
#include <QComboBox>
#include <QDoubleSpinBox>
#include <QDragEnterEvent>
#include <QDropEvent>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QIcon>
#include <QKeyEvent>
#include <QKeySequence>
#include <QLocale>
#include <QMenu>
#include <QMenuBar>
#include <QMimeData>
#include <QStyle>
#include <QSystemTrayIcon>
#include <QTabBar>
#include <QTabWidget>
#include <QTableWidget>
#include <QTextOption>
#include <QTimeEdit>
#include <QTreeWidget>
#include <QUrl>
#include <QWheelEvent>
#include <QScrollArea>
#include <QScrollBar>
#include <QFileDialog>
#include <QCloseEvent>
#include <QFont>
#include <QFrame>
#include <QImage>
#include <QMouseEvent>
#include <QPainter>
#include <QGroupBox>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMessageBox>
#include <QPalette>
#include <QPlainTextEdit>
#include <QPointer>
#include <QProgressBar>
#include <QPushButton>
#include <QRadioButton>
#include <QSlider>
#include <QStyleFactory>
#include <QTimer>
#include <QWidget>

#include <map>
#include <string>
#include <vector>

extern "C" {
// Zero asks the toolkit not to do what it does by itself.
typedef int (*neo_qt_event_fn)(void *context, int control, int event, double x, double y,
                               const char *text);
// One menu entry; `parent` is the index of the entry whose submenu it is in.
struct neo_qt_entry {
    int id;
    int parent;
    const char *text;
    const char *shortcut;
    int checkable, checked, enabled, separator, submenu;
};
}

namespace {

enum Kind {
    LABEL, BUTTON, TEXT_BOX, TEXT_AREA, CHECK_BOX, RADIO_BUTTON, COMBO_BOX,
    LIST_BOX, PROGRESS_BAR, SLIDER, NUMBER_BOX, GROUP_BOX, IMAGE, CANVAS, PANEL,
    SCROLL_BOX, FILE_PICKER, TABS, SPLIT, TABLE, TREE, DATE_PICKER, TIME_PICKER, LINK,
    SEPARATOR, COLOR_BUTTON, TOGGLE
};
enum Prop { CHECKED, VALUE, MIN, MAX, SELECTED, ENABLED, VISIBLE, SCROLL_X, SCROLL_Y };
enum Event {
    CLICK, CHANGE, TICK, CLOSE, MOUSE_DOWN, MOUSE_MOVE, MOUSE_UP, DOUBLE_CLICK, RIGHT_CLICK,
    MOUSE_ENTER, MOUSE_LEAVE, WHEEL, KEY_DOWN, KEY_UP, FOCUS, BLUR, DROP, RESIZE, MENU,
    COLUMN_CLICK, EDIT, CLOSING
};
// The "controls" of events that belong to none: the timer, windows (counting
// down from -2) and the tray icon.
const int TIMER_ID = -1;
const int TRAY_ID = -1000000;
int window_id(int index) { return -2 - index; }

int argc = 1;
char program[] = "neolove";
char *argv[] = {program, nullptr};

QApplication *app = nullptr;
class NeoWindow;
std::map<int, NeoWindow *> windows;
std::map<int, QWidget *> controls;
std::map<int, int> kinds;
// Scroll boxes: the widget inside the scroll area that holds their contents.
std::map<int, QWidget *> contents;
// File pickers: their path box.
std::map<int, QLineEdit *> pickers;
neo_qt_event_fn callback = nullptr;
void *callback_context = nullptr;
// Set while the script changes a control, so only user input raises events.
bool suppress = false;
thread_local std::string text_result;

struct Quiet {
    bool previous;
    Quiet() : previous(suppress) { suppress = true; }
    ~Quiet() { suppress = previous; }
};

bool emit_event(int id, int event, double x = 0, double y = 0, const QString &text = QString()) {
    if (suppress || !callback) return true;
    return callback(callback_context, id, event, x, y, text.toUtf8().constData()) != 0;
}

// A form's window: a menu bar, if it has one, above the body that holds the
// controls. Closing the main window ends the app; closing another form only
// hides it (the script can open it again) and reports "close".
class NeoWindow : public QWidget {
public:
    NeoWindow(int index, QWidget *owner)
        : QWidget(owner, owner ? Qt::Dialog : Qt::Window), index(index), body(new QWidget(this)) {
        setAcceptDrops(true);
        body->setMouseTracking(true);
    }
    int index;
    QWidget *body;
    QMenuBar *bar = nullptr;
    std::map<int, QAction *> actions;
    bool resizable = true;
    int limits[4] = {0, 0, 0, 0};

    int bar_height() const { return bar ? bar->sizeHint().height() : 0; }

    // Give the body this size, whatever is around it.
    void resize_body(int width, int height) {
        if (!resizable) setFixedSize(width, height + bar_height());
        resize(width, height + bar_height());
        arrange();
    }

    void apply_limits() {
        int bar = bar_height();
        if (!resizable) {
            setFixedSize(body->width(), body->height() + bar);
            return;
        }
        setMinimumSize(limits[0], limits[1] ? limits[1] + bar : 0);
        setMaximumSize(limits[2] ? limits[2] : QWIDGETSIZE_MAX,
                       limits[3] ? limits[3] + bar : QWIDGETSIZE_MAX);
    }

    void arrange() {
        int top = bar_height();
        if (bar) bar->setGeometry(0, 0, width(), top);
        QSize before = body->size();
        body->setGeometry(0, top, width(), qMax(1, height() - top));
        if (body->size() != before) emit_event(window_id(index), RESIZE, body->width(), body->height());
    }

protected:
    void resizeEvent(QResizeEvent *) override { arrange(); }
    void closeEvent(QCloseEvent *event) override {
        if (!emit_event(window_id(index), CLOSING)) {
            event->ignore();
            return;
        }
        emit_event(window_id(index), CLOSE);
        if (index == 0) {
            event->accept();
            QCoreApplication::exit(0);
        } else {
            event->ignore();
            hide();
        }
    }
};

// An on/off switch: a check box drawn as one.
class NeoToggle : public QCheckBox {
public:
    explicit NeoToggle(QWidget *parent) : QCheckBox(parent) {}

protected:
    bool hitButton(const QPoint &point) const override { return rect().contains(point); }
    void paintEvent(QPaintEvent *) override {
        QPainter painter(this);
        painter.setRenderHint(QPainter::Antialiasing);
        qreal height = qMin<qreal>(this->height(), 26), width = qMin<qreal>(this->width(), height * 1.9);
        QRectF track(1, (this->height() - height) / 2 + 1, width - 2, height - 2);
        QColor on = palette().color(QPalette::Highlight), off = palette().color(QPalette::Mid);
        QColor fill = isChecked() ? on : off;
        if (!isEnabled()) fill.setAlphaF(0.4);
        painter.setPen(hasFocus() ? QPen(palette().color(QPalette::WindowText), 1.2) : QPen(Qt::NoPen));
        painter.setBrush(fill);
        painter.drawRoundedRect(track, track.height() / 2, track.height() / 2);
        qreal knob = track.height() - 4;
        qreal x = isChecked() ? track.right() - 2 - knob : track.left() + 2;
        painter.setPen(Qt::NoPen);
        painter.setBrush(isEnabled() ? QColor(255, 255, 255) : QColor(255, 255, 255, 150));
        painter.drawEllipse(QRectF(x, track.top() + 2, knob, knob));
    }
};

QPointF where(const QMouseEvent *event) {
#if QT_VERSION >= QT_VERSION_CHECK(6, 0, 0)
    return event->position();
#else
    return event->localPos();
#endif
}

// Shows RGBA pixels drawn by the runtime (Image and Canvas controls) and
// reports the mouse in the control's own coordinates.
class NeoBitmap : public QWidget {
public:
    NeoBitmap(int id, bool canvas, QWidget *parent) : QWidget(parent), id(id), canvas(canvas) {
        setMouseTracking(canvas);
    }
    int id;
    bool canvas;
    bool pressed = false;
    QImage image;

protected:
    void paintEvent(QPaintEvent *) override {
        if (image.isNull()) return;
        QPainter painter(this);
        painter.setRenderHint(QPainter::SmoothPixmapTransform, !canvas);
        painter.drawImage(rect(), image);
    }
    void mousePressEvent(QMouseEvent *event) override {
        if (event->button() != Qt::LeftButton) return;
        pressed = true;
        QPointF point = where(event);
        emit_event(id, MOUSE_DOWN, point.x(), point.y());
    }
    void mouseMoveEvent(QMouseEvent *event) override {
        if (!canvas) return;
        QPointF point = where(event);
        emit_event(id, MOUSE_MOVE, point.x(), point.y());
    }
    void mouseReleaseEvent(QMouseEvent *event) override {
        if (event->button() != Qt::LeftButton) return;
        QPointF point = where(event);
        emit_event(id, MOUSE_UP, point.x(), point.y());
        if (pressed && rect().contains(point.toPoint())) emit_event(id, CLICK, point.x(), point.y());
        pressed = false;
    }
};

NeoWindow *window_at(int index) {
    auto found = windows.find(index);
    return found == windows.end() ? nullptr : found->second;
}

QColor rgb(unsigned value) {
    return QColor((value >> 16) & 0xff, (value >> 8) & 0xff, value & 0xff);
}

QWidget *find(int id) {
    auto found = controls.find(id);
    return found == controls.end() ? nullptr : found->second;
}

int kind_of(int id) {
    auto found = kinds.find(id);
    return found == kinds.end() ? -1 : found->second;
}

const char *CONTROL_ID = "neolove_id";

// The control that `widget` is part of, or -1. `outer` is the control's own
// widget.
int control_of(QWidget *widget, QWidget **outer = nullptr) {
    for (; widget && !widget->isWindow(); widget = widget->parentWidget()) {
        QVariant id = widget->property(CONTROL_ID);
        if (id.isValid()) {
            if (outer) *outer = widget;
            return id.toInt();
        }
    }
    return -1;
}

// "Ctrl+Shift+S", the way forms write shortcuts; empty for a modifier alone.
QString key_name(const QKeyEvent *event) {
    int key = event->key();
    QString name;
    switch (key) {
    case Qt::Key_Return:
    case Qt::Key_Enter: name = "Enter"; break;
    case Qt::Key_Escape: name = "Escape"; break;
    case Qt::Key_Space: name = "Space"; break;
    case Qt::Key_Tab:
    case Qt::Key_Backtab: name = "Tab"; break;
    case Qt::Key_Backspace: name = "Backspace"; break;
    case Qt::Key_Delete: name = "Delete"; break;
    case Qt::Key_Insert: name = "Insert"; break;
    case Qt::Key_Home: name = "Home"; break;
    case Qt::Key_End: name = "End"; break;
    case Qt::Key_PageUp: name = "PageUp"; break;
    case Qt::Key_PageDown: name = "PageDown"; break;
    case Qt::Key_Left: name = "Left"; break;
    case Qt::Key_Right: name = "Right"; break;
    case Qt::Key_Up: name = "Up"; break;
    case Qt::Key_Down: name = "Down"; break;
    case Qt::Key_Plus: name = "Plus"; break;
    case Qt::Key_Minus: name = "Minus"; break;
    case Qt::Key_Comma: name = "Comma"; break;
    default:
        if (key >= Qt::Key_F1 && key <= Qt::Key_F12) {
            name = QString("F%1").arg(key - Qt::Key_F1 + 1);
        } else if (key > 0x20 && key < 0x10000) {
            name = QString(QChar(key)).toUpper();
        } else {
            return name;
        }
    }
    QString modifiers;
    if (event->modifiers() & Qt::ControlModifier) modifiers += "Ctrl+";
    if (event->modifiers() & Qt::ShiftModifier) modifiers += "Shift+";
    if (event->modifiers() & Qt::AltModifier) modifiers += "Alt+";
    return modifiers + name;
}

// Sees every event before the widgets do, and reports what they don't.
class NeoFilter : public QObject {
public:
    using QObject::QObject;

protected:
    // Qt offers an event nobody took to the parent widget; report it once.
    ulong last_time = 0;
    int last_type = 0;
    bool seen(const QInputEvent *event) {
        bool same = event->timestamp() != 0 && ulong(event->timestamp()) == last_time && int(event->type()) == last_type;
        last_time = ulong(event->timestamp());
        last_type = int(event->type());
        return same;
    }

    // Qt makes a new menu event, without a time, for each parent.
    QPointer<QWidget> menu_from;
    QPoint menu_at;

    bool eventFilter(QObject *object, QEvent *event) override {
        if (event->type() == QEvent::MouseButtonPress || event->type() == QEvent::KeyPress) menu_from = nullptr;
        switch (event->type()) {
        case QEvent::MouseButtonPress:
        case QEvent::MouseButtonRelease:
        case QEvent::MouseButtonDblClick:
        case QEvent::MouseMove:
        case QEvent::ContextMenu:
        case QEvent::Wheel:
        case QEvent::KeyPress:
        case QEvent::KeyRelease:
        case QEvent::Enter:
        case QEvent::Leave:
        case QEvent::FocusIn:
        case QEvent::FocusOut:
        case QEvent::DragEnter:
        case QEvent::DragMove:
        case QEvent::Drop: break;
        default: return false;
        }
        auto *widget = qobject_cast<QWidget *>(object);
        if (!widget) return false;
        auto *window = dynamic_cast<NeoWindow *>(widget->window());
        if (!window) return false;
        QWidget *outer = window->body;
        int id = control_of(widget, &outer);
        bool in_body = id >= 0 || widget == window->body;
        int target = id >= 0 ? id : window_id(window->index);
        auto place = [&](QPointF point) {
            return widget == outer ? point : QPointF(widget->mapTo(window, point.toPoint()) - outer->mapTo(window, QPoint()));
        };
        bool bitmap = id >= 0 && (kind_of(id) == IMAGE || kind_of(id) == CANVAS);
        switch (event->type()) {
        case QEvent::MouseButtonPress:
        case QEvent::MouseButtonDblClick:
        case QEvent::MouseButtonRelease:
        case QEvent::MouseMove: {
            auto *mouse = static_cast<QMouseEvent *>(event);
            if (!in_body || seen(mouse)) return false;
            QPointF point = place(where(mouse));
            if (event->type() == QEvent::MouseMove) {
                if (!bitmap) emit_event(target, MOUSE_MOVE, point.x(), point.y());
                return false;
            }
            if (mouse->button() != Qt::LeftButton) return false;
            if (event->type() == QEvent::MouseButtonDblClick) {
                if (!bitmap) emit_event(target, MOUSE_DOWN, point.x(), point.y());
                emit_event(target, DOUBLE_CLICK, point.x(), point.y());
            } else if (!bitmap) {
                // The handler runs once the widget is done, so that it sees the
                // new state and may even remove the control.
                int kind = event->type() == QEvent::MouseButtonPress ? MOUSE_DOWN : MOUSE_UP;
                double x = point.x(), y = point.y();
                if (kind == MOUSE_DOWN) emit_event(target, kind, x, y);
                else QTimer::singleShot(0, qApp, [=] { emit_event(target, kind, x, y); });
            }
            return false;
        }
        case QEvent::ContextMenu: {
            auto *menu = static_cast<QContextMenuEvent *>(event);
            if (menu_from && menu_at == menu->globalPos() && widget->isAncestorOf(menu_from)) return false;
            menu_from = widget;
            menu_at = menu->globalPos();
            if (!in_body) return false;
            QPointF point = place(menu->pos());
            return !emit_event(target, RIGHT_CLICK, point.x(), point.y());
        }
        case QEvent::Wheel: {
            auto *wheel = static_cast<QWheelEvent *>(event);
            if (!in_body || seen(wheel) || wheel->angleDelta().y() == 0) return false;
#if QT_VERSION >= QT_VERSION_CHECK(5, 14, 0)
            QPointF point = place(wheel->position());
#else
            QPointF point = place(wheel->posF());
#endif
            return !emit_event(target, WHEEL, point.x(), point.y(),
                               QString::number(wheel->angleDelta().y() / 120.0));
        }
        case QEvent::KeyPress:
        case QEvent::KeyRelease: {
            auto *key = static_cast<QKeyEvent *>(event);
            // Its own popups and menus use the keys themselves.
            if (seen(key) || QApplication::activePopupWidget()) return false;
            QString name = key_name(key);
            if (name.isEmpty()) return false;
            if (event->type() == QEvent::KeyRelease) {
                if (!key->isAutoRepeat()) emit_event(target, KEY_UP, 0, 0, name);
                return false;
            }
            return !emit_event(target, KEY_DOWN, 0, 0, name);
        }
        case QEvent::Enter:
        case QEvent::Leave:
            if (widget == outer && in_body)
                emit_event(target, event->type() == QEvent::Enter ? MOUSE_ENTER : MOUSE_LEAVE);
            return false;
        case QEvent::FocusIn:
        case QEvent::FocusOut:
            if (id < 0 || static_cast<QFocusEvent *>(event)->reason() == Qt::PopupFocusReason) return false;
            emit_event(id, event->type() == QEvent::FocusIn ? FOCUS : BLUR);
            return false;
        default: {
            auto *drop = static_cast<QDropEvent *>(event);
            QStringList paths;
            if (drop->mimeData()) {
                for (const QUrl &url : drop->mimeData()->urls())
                    if (url.isLocalFile()) paths << url.toLocalFile();
            }
            if (paths.isEmpty()) return false;
            drop->setDropAction(Qt::CopyAction);
            drop->accept();
            if (event->type() == QEvent::Drop) {
#if QT_VERSION >= QT_VERSION_CHECK(6, 0, 0)
                QPoint at = drop->position().toPoint();
#else
                QPoint at = drop->pos();
#endif
                QPoint point = widget->mapTo(window, at) - window->body->pos();
                emit_event(window_id(window->index), DROP, point.x(), point.y(), paths.join('\n'));
            }
            return true;
        }
        }
    }
};

QSystemTrayIcon *tray = nullptr;

// Fill `menu` (or the menu bar) with entries. Choosing one reports its id, or
// calls `chosen`.
void fill_menu(QWidget *root, const neo_qt_entry *entries, int count, std::map<int, QAction *> *actions,
               bool report) {
    std::vector<QMenu *> menus(count, nullptr);
    for (int i = 0; i < count; ++i) {
        const neo_qt_entry &entry = entries[i];
        QWidget *owner = entry.parent >= 0 ? menus[entry.parent] : root;
        if (!owner) continue;
        QString text = QString::fromUtf8(entry.text);
        QAction *action;
        if (entry.submenu) {
            menus[i] = new QMenu(text, owner);
            action = menus[i]->menuAction();
        } else {
            action = new QAction(entry.separator ? QString() : text, owner);
            action->setSeparator(entry.separator);
        }
        action->setMenuRole(QAction::NoRole);
        action->setEnabled(entry.enabled);
        if (entry.checkable && !entry.submenu) {
            action->setCheckable(true);
            action->setChecked(entry.checked);
        }
        QString shortcut = QString::fromUtf8(entry.shortcut);
        if (!shortcut.isEmpty()) {
            shortcut.replace("Plus", "+").replace("Minus", "-").replace("Comma", ",");
            action->setShortcut(QKeySequence(shortcut));
        }
        int id = entry.id;
        action->setData(id);
        if (report && !entry.submenu)
            QObject::connect(action, &QAction::triggered, [id] { emit_event(id, MENU); });
        owner->addAction(action);
        if (actions) (*actions)[id] = action;
    }
}

QStringList split(const QString &text, char separator) { return text.split(QChar(separator)); }

// Colors, applied to the parts of the palette a widget may use.
void apply_colors(QWidget *widget, int kind) {
    QColor color(widget->property("neolove_color").toString());
    QColor background(widget->property("neolove_background").toString());
    if (kind == LINK) {
        QString shown = color.isValid() ? color.name() : widget->palette().color(QPalette::Link).name();
        widget->setStyleSheet(QString("QPushButton{border:none;padding:0;text-align:left;"
                                      "text-decoration:underline;color:%1;background:%2}"
                                      "QPushButton:focus{outline:1px dotted}"
                                      "QPushButton:disabled{color:palette(mid)}")
                                  .arg(shown, background.isValid() ? background.name() : "transparent"));
        return;
    }
    QPalette palette = QApplication::palette(widget);
    if (color.isValid()) {
        for (auto role : {QPalette::WindowText, QPalette::Text, QPalette::ButtonText}) {
            QColor dim = color;
            dim.setAlphaF(0.5);
            palette.setColor(role, color);
            palette.setColor(QPalette::Disabled, role, dim);
        }
    }
    if (background.isValid()) {
        for (auto role : {QPalette::Window, QPalette::Base, QPalette::Button}) palette.setColor(role, background);
    }
    widget->setPalette(palette);
    bool plain = kind == LABEL || kind == PANEL || kind == GROUP_BOX || kind == CHECK_BOX || kind == RADIO_BUTTON;
    if (plain) widget->setAutoFillBackground(background.isValid());
    if (kind == SCROLL_BOX) {
        auto *area = static_cast<QScrollArea *>(widget);
        area->viewport()->setAutoFillBackground(background.isValid());
        // What is inside keeps its own colors.
        area->widget()->setPalette(QApplication::palette());
    }
}

void style_separator(QFrame *line, int width, int height) {
    line->setFrameShape(width >= height ? QFrame::HLine : QFrame::VLine);
}

std::map<int, std::vector<QTreeWidgetItem *>> tree_items;

} // namespace

extern "C" {

// Create the application. `unified` applies one look (Fusion style plus the
// given palette and font) instead of the desktop's.
int neo_qt_init(int unified, const char *font_family, int font_px, unsigned window_rgb,
                unsigned text_rgb, unsigned button_rgb, unsigned field_rgb, unsigned accent_rgb) {
    if (!app) app = new QApplication(argc, argv);
    if (unified) {
        QApplication::setStyle(QStyleFactory::create("Fusion"));
        QPalette palette;
        palette.setColor(QPalette::Window, rgb(window_rgb));
        palette.setColor(QPalette::WindowText, rgb(text_rgb));
        palette.setColor(QPalette::Base, rgb(field_rgb));
        palette.setColor(QPalette::AlternateBase, rgb(window_rgb));
        palette.setColor(QPalette::Text, rgb(text_rgb));
        palette.setColor(QPalette::Button, rgb(button_rgb));
        palette.setColor(QPalette::ButtonText, rgb(text_rgb));
        palette.setColor(QPalette::Highlight, rgb(accent_rgb));
        palette.setColor(QPalette::HighlightedText, QColor(255, 255, 255));
        QApplication::setPalette(palette);
        QFont font(QString::fromUtf8(font_family));
        font.setPixelSize(font_px > 0 ? font_px : 13);
        QApplication::setFont(font);
    }
    app->installEventFilter(new NeoFilter(app));
    // Hidden dialogs must not keep the app alive once the main window closes.
    QApplication::setQuitOnLastWindowClosed(false);
    return 1;
}

// Create form window `index` (0 is the main window), hidden.
int neo_qt_add_window(int index, const char *title, int width, int height, int resizable) {
    if (!app || window_at(index)) return 0;
    auto *window = new NeoWindow(index, index == 0 ? nullptr : window_at(0));
    window->setWindowTitle(QString::fromUtf8(title));
    window->resizable = resizable;
    window->resize_body(width, height);
    windows[index] = window;
    return 1;
}

void neo_qt_show_window(int index, int visible, int modal) {
    NeoWindow *window = window_at(index);
    if (!window) return;
    if (!visible) {
        window->hide();
        return;
    }
    if (window->isHidden() && index != 0) {
        window->setWindowModality(modal ? Qt::ApplicationModal : Qt::NonModal);
    }
    window->show();
    window->raise();
    window->activateWindow();
}

int neo_qt_add(int window_index, int id, int kind, int x, int y, int width, int height,
               const char *text, int checked, double value, double minimum, double maximum,
               int selected, int enabled, int visible, int host) {
    NeoWindow *form = window_at(window_index);
    if (!form) return 0;
    // Inside a scroll box, controls are children of its scrolling contents.
    QWidget *window = form->body;
    if (host >= 0) {
        auto found = contents.find(host);
        if (found == contents.end()) return 0;
        window = found->second;
    }
    QString label = QString::fromUtf8(text);
    QWidget *widget = nullptr;
    switch (kind) {
    case LABEL: {
        auto *control = new QLabel(label, window);
        control->setWordWrap(height > 30);
        control->setAlignment(Qt::AlignLeft | Qt::AlignVCenter);
        widget = control;
        break;
    }
    case BUTTON: {
        auto *control = new QPushButton(label, window);
        QObject::connect(control, &QPushButton::clicked, [id] { emit_event(id, CLICK); });
        widget = control;
        break;
    }
    case TEXT_BOX: {
        auto *control = new QLineEdit(label, window);
        QObject::connect(control, &QLineEdit::textEdited, [id] { emit_event(id, CHANGE); });
        widget = control;
        break;
    }
    case TEXT_AREA: {
        auto *control = new QPlainTextEdit(label, window);
        QObject::connect(control, &QPlainTextEdit::textChanged, [id] { emit_event(id, CHANGE); });
        widget = control;
        break;
    }
    case CHECK_BOX: {
        auto *control = new QCheckBox(label, window);
        control->setChecked(checked);
        QObject::connect(control, &QCheckBox::clicked, [id] { emit_event(id, CLICK); });
        widget = control;
        break;
    }
    case RADIO_BUTTON: {
        auto *control = new QRadioButton(label, window);
        // The runtime groups radio buttons by the form's group property.
        control->setAutoExclusive(false);
        control->setChecked(checked);
        QObject::connect(control, &QRadioButton::clicked, [id] { emit_event(id, CLICK); });
        widget = control;
        break;
    }
    case COMBO_BOX: {
        auto *control = new QComboBox(window);
        QObject::connect(control, QOverload<int>::of(&QComboBox::activated),
                         [id](int) { emit_event(id, CHANGE); });
        widget = control;
        break;
    }
    case LIST_BOX: {
        auto *control = new QListWidget(window);
        QObject::connect(control, &QListWidget::currentRowChanged, [id, control](int) {
            if (control->selectionMode() == QAbstractItemView::SingleSelection) emit_event(id, CHANGE);
        });
        QObject::connect(control, &QListWidget::itemSelectionChanged, [id, control] {
            if (control->selectionMode() != QAbstractItemView::SingleSelection) emit_event(id, CHANGE);
        });
        widget = control;
        break;
    }
    case PROGRESS_BAR: {
        auto *control = new QProgressBar(window);
        control->setRange((int)minimum, (int)maximum);
        control->setValue((int)value);
        widget = control;
        break;
    }
    case SLIDER: {
        auto *control = new QSlider(Qt::Horizontal, window);
        control->setRange((int)minimum, (int)maximum);
        control->setValue((int)value);
        QObject::connect(control, &QSlider::valueChanged, [id](int) { emit_event(id, CHANGE); });
        widget = control;
        break;
    }
    case NUMBER_BOX: {
        auto *control = new QDoubleSpinBox(window);
        control->setDecimals(0);
        control->setRange(minimum, maximum);
        control->setValue(value);
        QObject::connect(control, QOverload<double>::of(&QDoubleSpinBox::valueChanged),
                         [id](double) { emit_event(id, CHANGE); });
        widget = control;
        break;
    }
    case GROUP_BOX: {
        // Its contents are sibling widgets on top of it.
        widget = new QGroupBox(label, window);
        break;
    }
    case PANEL: {
        auto *control = new QFrame(window);
        control->setFrameShape(checked ? QFrame::StyledPanel : QFrame::NoFrame);
        widget = control;
        break;
    }
    case SCROLL_BOX: {
        auto *control = new QScrollArea(window);
        control->setFrameShape(checked ? QFrame::StyledPanel : QFrame::NoFrame);
        control->setWidgetResizable(false);
        auto *inside = new QWidget();
        inside->resize(1, 1);
        control->setWidget(inside);
        // Let the window's background show through, like a panel.
        control->viewport()->setAutoFillBackground(false);
        inside->setAutoFillBackground(false);
        contents[id] = inside;
        widget = control;
        break;
    }
    case FILE_PICKER: {
        auto *control = new QWidget(window);
        auto *layout = new QHBoxLayout(control);
        layout->setContentsMargins(0, 0, 0, 0);
        layout->setSpacing(6);
        auto *path = new QLineEdit(label, control);
        auto *browse = new QPushButton(QStringLiteral("Browse..."), control);
        layout->addWidget(path, 1);
        layout->addWidget(browse);
        QObject::connect(path, &QLineEdit::textEdited, [id] { emit_event(id, CHANGE); });
        // The runtime opens the dialog, so it works the same in tests.
        QObject::connect(browse, &QPushButton::clicked, [id] { emit_event(id, CLICK); });
        pickers[id] = path;
        control->setFocusProxy(path);
        widget = control;
        break;
    }
    case IMAGE:
    case CANVAS:
        widget = new NeoBitmap(id, kind == CANVAS, window);
        break;
    case TABS: {
        // The pages are empty; their controls are siblings on top of it.
        auto *control = new QTabWidget(window);
        QObject::connect(control, &QTabWidget::currentChanged, [id](int) { emit_event(id, CHANGE); });
        widget = control;
        break;
    }
    case TABLE: {
        auto *control = new QTableWidget(window);
        control->setSelectionBehavior(QAbstractItemView::SelectRows);
        control->setSelectionMode(QAbstractItemView::SingleSelection);
        control->setEditTriggers(QAbstractItemView::NoEditTriggers);
        control->setAlternatingRowColors(true);
        control->verticalHeader()->hide();
        control->verticalHeader()->setDefaultSectionSize(26);
        control->horizontalHeader()->setHighlightSections(false);
        control->horizontalHeader()->setSectionsClickable(true);
        control->setTabKeyNavigation(false);
        QObject::connect(control, &QTableWidget::itemSelectionChanged, [id] { emit_event(id, CHANGE); });
        QObject::connect(control, &QTableWidget::cellChanged, [id, control](int row, int column) {
            if (QTableWidgetItem *item = control->item(row, column)) emit_event(id, EDIT, row, column, item->text());
        });
        QObject::connect(control->horizontalHeader(), &QHeaderView::sectionClicked,
                         [id](int column) { emit_event(id, COLUMN_CLICK, column); });
        widget = control;
        break;
    }
    case TREE: {
        auto *control = new QTreeWidget(window);
        control->setHeaderHidden(true);
        QObject::connect(control, &QTreeWidget::currentItemChanged, [id] { emit_event(id, CHANGE); });
        widget = control;
        break;
    }
    case DATE_PICKER: {
        auto *control = new QDateEdit(QDate::currentDate(), window);
        control->setCalendarPopup(true);
        QDate date = QDate::fromString(label, "yyyy-M-d");
        if (date.isValid()) control->setDate(date);
        QObject::connect(control, &QDateEdit::dateChanged, [id] { emit_event(id, CHANGE); });
        widget = control;
        break;
    }
    case TIME_PICKER: {
        QTime now = QTime::currentTime();
        auto *control = new QTimeEdit(QTime(now.hour(), now.minute()), window);
        QTime time = QTime::fromString(label, "H:m");
        if (time.isValid()) control->setTime(time);
        QString format = QLocale::system().timeFormat(QLocale::ShortFormat);
        control->setDisplayFormat(format.remove(":ss").remove(".ss"));
        QObject::connect(control, &QTimeEdit::timeChanged, [id] { emit_event(id, CHANGE); });
        widget = control;
        break;
    }
    case LINK: {
        auto *control = new QPushButton(label, window);
        control->setCursor(Qt::PointingHandCursor);
        QObject::connect(control, &QPushButton::clicked, [id] { emit_event(id, CLICK); });
        apply_colors(control, LINK);
        widget = control;
        break;
    }
    case SEPARATOR: {
        auto *control = new QFrame(window);
        style_separator(control, width, height);
        control->setFrameShadow(QFrame::Sunken);
        widget = control;
        break;
    }
    case TOGGLE: {
        auto *control = new NeoToggle(window);
        control->setChecked(checked);
        QObject::connect(control, &QCheckBox::clicked, [id] { emit_event(id, CLICK); });
        widget = control;
        break;
    }
    default:
        return 0;
    }
    widget->setProperty(CONTROL_ID, id);
    widget->setMouseTracking(true);
    if (auto *area = qobject_cast<QAbstractScrollArea *>(widget)) area->viewport()->setMouseTracking(true);
    widget->setGeometry(x, y, width, height);
    widget->setEnabled(enabled);
    // Shown with its parent; added to a window that is already open, it
    // must be shown explicitly.
    widget->setVisible(visible != 0);
    controls[id] = widget;
    kinds[id] = kind;
    (void)selected;
    return 1;
}

void neo_qt_remove(int id) {
    QWidget *widget = find(id);
    if (!widget) return;
    controls.erase(id);
    kinds.erase(id);
    contents.erase(id);
    pickers.erase(id);
    tree_items.erase(id);
    // It may still get events until it is deleted.
    widget->setProperty(CONTROL_ID, QVariant());
    Quiet quiet;
    widget->hide();
    widget->deleteLater();
}

void neo_qt_set_content_size(int id, int width, int height) {
    auto found = contents.find(id);
    if (found != contents.end()) found->second->resize(width < 1 ? 1 : width, height < 1 ? 1 : height);
}

void neo_qt_set_rect(int id, int x, int y, int width, int height) {
    QWidget *widget = find(id);
    if (!widget) return;
    widget->setGeometry(x, y, width, height);
    if (kind_of(id) == SEPARATOR) style_separator(static_cast<QFrame *>(widget), width, height);
}

// Show `width` x `height` RGBA pixels in an Image or Canvas control, or as a
// button's icon at half that size.
void neo_qt_set_image(int id, const unsigned char *rgba, int width, int height) {
    if (auto *button = qobject_cast<QPushButton *>(find(id))) {
        QImage image(rgba, width, height, width * 4, QImage::Format_RGBA8888);
        button->setIcon(QIcon(QPixmap::fromImage(image.copy())));
        button->setIconSize(QSize(width / 2, height / 2));
        return;
    }
    auto *view = dynamic_cast<NeoBitmap *>(find(id));
    if (!view || width <= 0 || height <= 0) return;
    view->image = QImage(rgba, width, height, width * 4, QImage::Format_RGBA8888).copy();
    view->update();
}

void neo_qt_set_items(int id, const char *const *items, int count) {
    Quiet quiet;
    QWidget *widget = find(id);
    QStringList list;
    for (int i = 0; i < count; ++i) list << QString::fromUtf8(items[i]);
    if (auto *combo = qobject_cast<QComboBox *>(widget)) {
        combo->clear();
        combo->addItems(list);
    } else if (auto *box = qobject_cast<QListWidget *>(widget)) {
        box->clear();
        box->addItems(list);
    } else if (auto *tabs = qobject_cast<QTabWidget *>(widget)) {
        int current = tabs->currentIndex();
        while (tabs->count() > count) {
            QWidget *page = tabs->widget(tabs->count() - 1);
            tabs->removeTab(tabs->count() - 1);
            page->deleteLater();
        }
        for (int i = 0; i < count; ++i) {
            if (i < tabs->count()) tabs->setTabText(i, list[i]);
            else tabs->addTab(new QWidget(), list[i]);
        }
        tabs->setCurrentIndex(qBound(0, current, count - 1));
    } else if (auto *tree = qobject_cast<QTreeWidget *>(widget)) {
        // Each item is its depth, a tab and its text.
        tree->clear();
        auto &all = tree_items[id];
        all.clear();
        std::vector<QTreeWidgetItem *> path;
        for (const QString &item : list) {
            size_t depth = size_t(item.section('\t', 0, 0).toInt());
            path.resize(qMin(depth, path.size()));
            auto *node = path.empty() ? new QTreeWidgetItem(tree) : new QTreeWidgetItem(path.back());
            node->setText(0, item.section('\t', 1));
            path.push_back(node);
            all.push_back(node);
        }
        tree->expandAll();
    }
}

// Fields are separated by \x1f and records by \x1e. A column is its title,
// width and alignment.
void neo_qt_set_rows(int id, const char *columns, const char *rows, int count) {
    Quiet quiet;
    auto *table = qobject_cast<QTableWidget *>(find(id));
    if (!table) return;
    QString described = QString::fromUtf8(columns);
    QStringList list = described.isEmpty() ? QStringList() : split(described, '\x1e');
    bool same = table->property("neolove_columns").toString() == described;
    std::vector<int> align;
    if (!same) {
        table->setProperty("neolove_columns", described);
        table->setColumnCount(int(list.size()));
    }
    for (int i = 0; i < list.size(); ++i) {
        QStringList column = split(list[i], '\x1f');
        int side = column.value(2) == "right" ? Qt::AlignRight : column.value(2) == "center" ? Qt::AlignHCenter : Qt::AlignLeft;
        align.push_back(side | Qt::AlignVCenter);
        if (same) continue;
        auto *header = new QTableWidgetItem(column.value(0));
        header->setTextAlignment(align.back());
        table->setHorizontalHeaderItem(i, header);
        table->setColumnWidth(i, column.value(1).toInt());
    }
    table->setRowCount(count);
    QStringList lines = count ? split(QString::fromUtf8(rows), '\x1e') : QStringList();
    for (int row = 0; row < count; ++row) {
        QStringList cells = split(lines.value(row), '\x1f');
        for (int column = 0; column < list.size(); ++column) {
            QString text = cells.value(column);
            QTableWidgetItem *item = table->item(row, column);
            if (!item) {
                item = new QTableWidgetItem();
                table->setItem(row, column, item);
            }
            if (item->text() != text) item->setText(text);
            if (item->textAlignment() != align[column]) item->setTextAlignment(align[column]);
        }
    }
}

int neo_qt_set_option(int id, const char *name, const char *text) {
    Quiet quiet;
    QWidget *widget = find(id);
    if (!widget) return 1;
    int kind = kind_of(id);
    QString option = QString::fromUtf8(name), value = QString::fromUtf8(text);
    bool on = value == "1";
    QLineEdit *line = kind == TEXT_BOX ? static_cast<QLineEdit *>(widget) : kind == FILE_PICKER ? pickers[id] : nullptr;
    auto *combo = qobject_cast<QComboBox *>(widget);
    if (combo && combo->isEditable()) line = combo->lineEdit();
    auto *area = qobject_cast<QPlainTextEdit *>(widget);
    auto *spin = qobject_cast<QDoubleSpinBox *>(widget);
    if (option == "tooltip") {
        widget->setToolTip(value);
    } else if (option == "font") {
        QStringList parts = split(value, '\n');
        QFont font = QApplication::font(widget);
        if (!parts.value(0).isEmpty()) font.setFamily(parts[0]);
        double size = parts.value(1).toDouble();
        if (size > 0) font.setPixelSize(qMax(1, qRound(size)));
        font.setBold(parts.value(2) == "1");
        font.setItalic(parts.value(3) == "1");
        font.setUnderline(parts.value(4) == "1");
        widget->setFont(font);
    } else if (option == "color" || option == "background") {
        widget->setProperty(option == "color" ? "neolove_color" : "neolove_background", value);
        apply_colors(widget, kind);
    } else if (option == "align") {
        Qt::Alignment side = value == "right" ? Qt::AlignRight : value == "center" ? Qt::AlignHCenter : Qt::AlignLeft;
        if (auto *label = qobject_cast<QLabel *>(widget)) label->setAlignment(side | Qt::AlignVCenter);
        if (line) line->setAlignment(side | Qt::AlignVCenter);
        if (spin) spin->setAlignment(side | Qt::AlignVCenter);
        if (area) {
            QTextOption all = area->document()->defaultTextOption();
            all.setAlignment(side);
            area->document()->setDefaultTextOption(all);
        }
    } else if (option == "cursor") {
        static const std::map<QString, Qt::CursorShape> shapes = {
            {"hand", Qt::PointingHandCursor}, {"text", Qt::IBeamCursor}, {"cross", Qt::CrossCursor},
            {"wait", Qt::WaitCursor}, {"move", Qt::SizeAllCursor}, {"horizontal", Qt::SizeHorCursor},
            {"vertical", Qt::SizeVerCursor}, {"no", Qt::ForbiddenCursor}};
        auto shape = shapes.find(value);
        QWidget *shown = area ? area->viewport() : widget;
        if (shape == shapes.end()) shown->unsetCursor();
        else shown->setCursor(shape->second);
    } else if (option == "placeholder") {
        if (line) line->setPlaceholderText(value);
        if (area) area->setPlaceholderText(value);
    } else if (option == "readonly") {
        if (line) line->setReadOnly(on);
        if (area) area->setReadOnly(on);
        if (auto *box = qobject_cast<QAbstractSpinBox *>(widget)) box->setReadOnly(on);
    } else if (option == "password") {
        if (line) line->setEchoMode(on ? QLineEdit::Password : QLineEdit::Normal);
    } else if (option == "nowrap") {
        if (area) area->setLineWrapMode(on ? QPlainTextEdit::NoWrap : QPlainTextEdit::WidgetWidth);
    } else if (option == "maxlength") {
        int most = value.toInt();
        if (line) line->setMaxLength(most > 0 ? most : 32767);
        if (area) {
            area->setProperty("neolove_most", most);
            if (!area->property("neolove_limited").toBool()) {
                area->setProperty("neolove_limited", true);
                QObject::connect(area, &QPlainTextEdit::textChanged, [area] {
                    int most = area->property("neolove_most").toInt();
                    QString now = area->toPlainText();
                    if (most <= 0 || now.size() <= most) return;
                    // Undoing keeps the cursor and what was there before.
                    QTextCursor cursor = area->textCursor();
                    int extra = int(now.size()) - most;
                    cursor.movePosition(QTextCursor::Left, QTextCursor::KeepAnchor, qMin(extra, cursor.position()));
                    cursor.removeSelectedText();
                });
            }
        }
    } else if (option == "multi") {
        auto mode = on ? QAbstractItemView::ExtendedSelection : QAbstractItemView::SingleSelection;
        if (kind == LIST_BOX || kind == TABLE) static_cast<QAbstractItemView *>(widget)->setSelectionMode(mode);
    } else if (option == "editable") {
        if (combo) {
            QString before = combo->currentText();
            combo->setEditable(on);
            combo->setInsertPolicy(QComboBox::NoInsert);
            if (on) {
                combo->setEditText(before);
                QObject::connect(combo->lineEdit(), &QLineEdit::textEdited, [id] { emit_event(id, CHANGE); });
            }
        }
        if (kind == TABLE) {
            auto triggers = QAbstractItemView::DoubleClicked | QAbstractItemView::EditKeyPressed;
            static_cast<QTableWidget *>(widget)->setEditTriggers(on ? triggers : QAbstractItemView::NoEditTriggers);
        }
    } else if (option == "vertical") {
        if (kind == SLIDER) static_cast<QSlider *>(widget)->setOrientation(on ? Qt::Vertical : Qt::Horizontal);
    } else if (option == "indeterminate") {
        if (kind == PROGRESS_BAR) {
            auto *bar = static_cast<QProgressBar *>(widget);
            // Qt shows a bar without a range as busy.
            if (on) {
                bar->setProperty("neolove_range", QPoint(bar->minimum(), bar->maximum()));
                bar->setRange(0, 0);
            } else {
                QPoint range = bar->property("neolove_range").toPoint();
                bar->setRange(range.x(), range.y());
            }
        }
    } else if (option == "step") {
        if (spin) spin->setSingleStep(value.toDouble());
        if (kind == SLIDER) static_cast<QSlider *>(widget)->setSingleStep(qMax(1, qRound(value.toDouble())));
    } else if (option == "decimals") {
        if (spin) spin->setDecimals(value.toInt());
    } else if (option == "pressed") {
        if (auto *button = qobject_cast<QPushButton *>(widget)) {
            button->setCheckable(true);
            button->setChecked(on);
            button->setFlat(!on);
        }
    } else if (option == "flat") {
        if (auto *button = qobject_cast<QPushButton *>(widget)) {
            button->setFlat(on);
            button->setFocusPolicy(Qt::NoFocus);
        }
    } else if (option == "sort") {
        if (kind == TABLE) {
            auto *header = static_cast<QTableWidget *>(widget)->horizontalHeader();
            header->setSortIndicatorShown(true);
            header->setSortIndicator(value.section(' ', 0, 0).toInt(),
                                     value.section(' ', 1) == "desc" ? Qt::DescendingOrder : Qt::AscendingOrder);
        }
    } else if (option == "selection") {
        QStringList rows = value.isEmpty() ? QStringList() : value.split(',');
        if (kind == LIST_BOX) {
            auto *list = static_cast<QListWidget *>(widget);
            list->clearSelection();
            for (const QString &row : rows)
                if (auto *item = list->item(row.toInt())) item->setSelected(true);
        } else if (kind == TABLE) {
            auto *table = static_cast<QTableWidget *>(widget);
            table->clearSelection();
            for (const QString &row : rows)
                for (int column = 0; column < table->columnCount(); ++column)
                    if (auto *item = table->item(row.toInt(), column)) item->setSelected(true);
        }
    }
    return 1;
}

const char *neo_qt_option(int id, const char *name) {
    QStringList rows;
    auto *view = qobject_cast<QAbstractItemView *>(find(id));
    if (view && QString(name) == "selection" && view->selectionModel()) {
        for (const QModelIndex &index : view->selectionModel()->selectedIndexes()) {
            QString row = QString::number(index.row());
            if (!rows.contains(row)) rows << row;
        }
    }
    text_result = rows.join(',').toUtf8().toStdString();
    return text_result.c_str();
}

int neo_qt_natural_width(int id) {
    QWidget *widget = find(id);
    if (!widget) return 0;
    widget->ensurePolished();
    return widget->sizeHint().width();
}

void neo_qt_focus(int id) {
    if (QWidget *widget = find(id)) widget->setFocus(Qt::OtherFocusReason);
}

int neo_qt_focused(void) { return control_of(QApplication::focusWidget()); }

void neo_qt_set_tab_order(const int *ids, int count) {
    QWidget *before = nullptr;
    for (int i = 0; i < count; ++i) {
        QWidget *widget = find(ids[i]);
        if (!widget) continue;
        if (before) QWidget::setTabOrder(before, widget);
        before = widget;
    }
}

void neo_qt_set_window_option(int index, const char *name, const char *text) {
    NeoWindow *window = window_at(index);
    if (!window) return;
    QString option = QString::fromUtf8(name), value = QString::fromUtf8(text);
    if (option == "limits") {
        QStringList sizes = value.split(' ');
        for (int i = 0; i < 4; ++i) window->limits[i] = qMax(0, qRound(sizes.value(i).toDouble()));
        window->apply_limits();
    } else if (option == "resizable") {
        bool resizable = value == "1";
        if (window->resizable == resizable) return;
        window->resizable = resizable;
        window->apply_limits();
    } else if (option == "topmost") {
        bool on = value == "1";
        if (bool(window->windowFlags() & Qt::WindowStaysOnTopHint) == on) return;
        bool shown = window->isVisible();
        window->setWindowFlag(Qt::WindowStaysOnTopHint, on);
        // Changing a flag hides the window.
        if (shown) window->show();
    } else if (option == "icon") {
        window->setWindowIcon(QIcon(value));
    }
}

// x, y, width and height of the window's contents. Returns 0 when the place
// is unknown.
int neo_qt_frame(int index, double *out) {
    NeoWindow *window = window_at(index);
    if (!window) return 0;
    out[0] = window->x();
    out[1] = window->y();
    out[2] = window->body->width();
    out[3] = window->body->height();
    return !QGuiApplication::platformName().startsWith("wayland");
}

void neo_qt_set_frame(int index, int move, int x, int y, int width, int height) {
    NeoWindow *window = window_at(index);
    if (!window) return;
    Quiet quiet;
    window->resize_body(width, height);
    if (move) window->move(x, y);
}

int neo_qt_window_state(int index) {
    NeoWindow *window = window_at(index);
    if (!window) return 0;
    if (window->isMinimized()) return 1;
    if (window->isFullScreen()) return 3;
    return window->isMaximized() ? 2 : 0;
}

void neo_qt_set_window_state(int index, int state) {
    static const Qt::WindowState states[] = {Qt::WindowNoState, Qt::WindowMinimized, Qt::WindowMaximized,
                                             Qt::WindowFullScreen};
    NeoWindow *window = window_at(index);
    if (window && state >= 0 && state < 4) window->setWindowState(states[state]);
}

void neo_qt_set_menu(int index, const neo_qt_entry *entries, int count) {
    NeoWindow *window = window_at(index);
    if (!window) return;
    Quiet quiet;
    QSize body = window->body->size();
    if (window->bar) {
        // It may be running the action that asked for this.
        window->bar->hide();
        window->bar->deleteLater();
        for (auto &entry : window->actions) entry.second->setShortcut(QKeySequence());
        window->bar = nullptr;
    }
    window->actions.clear();
    if (count > 0) {
        window->bar = new QMenuBar(window);
        window->bar->setNativeMenuBar(false);
        fill_menu(window->bar, entries, count, &window->actions, true);
        window->bar->setVisible(true);
    }
    // The menu goes on top of the contents, not over them.
    window->resize_body(body.width(), body.height());
    window->apply_limits();
}

void neo_qt_update_menu(int index, const neo_qt_entry *entry) {
    NeoWindow *window = window_at(index);
    if (!window) return;
    auto found = window->actions.find(entry->id);
    if (found == window->actions.end()) return;
    Quiet quiet;
    found->second->setText(QString::fromUtf8(entry->text));
    found->second->setEnabled(entry->enabled);
    if (found->second->isCheckable()) found->second->setChecked(entry->checked);
}

// Show a menu at the pointer; the chosen entry's id, or -1.
int neo_qt_popup(int index, const neo_qt_entry *entries, int count) {
    QMenu menu(window_at(index));
    fill_menu(&menu, entries, count, nullptr, false);
    QAction *chosen = menu.exec(QCursor::pos());
    return chosen ? chosen->data().toInt() : -1;
}

int neo_qt_set_tray(const unsigned char *rgba, int width, int height, const char *tooltip,
                    const neo_qt_entry *entries, int count) {
    if (!rgba) {
        delete tray;
        tray = nullptr;
        return 1;
    }
    if (!QSystemTrayIcon::isSystemTrayAvailable()) return 0;
    if (!tray) {
        tray = new QSystemTrayIcon(app);
        QObject::connect(tray, &QSystemTrayIcon::activated, [](QSystemTrayIcon::ActivationReason reason) {
            if (reason == QSystemTrayIcon::Trigger) emit_event(TRAY_ID, CLICK);
            if (reason == QSystemTrayIcon::DoubleClick) emit_event(TRAY_ID, DOUBLE_CLICK);
        });
    }
    QImage image(rgba, width, height, width * 4, QImage::Format_RGBA8888);
    tray->setIcon(QIcon(QPixmap::fromImage(image.copy())));
    tray->setToolTip(QString::fromUtf8(tooltip));
    QMenu *before = tray->contextMenu();
    auto *menu = new QMenu();
    fill_menu(menu, entries, count, nullptr, true);
    tray->setContextMenu(count ? menu : nullptr);
    if (!count) menu->deleteLater();
    if (before) before->deleteLater();
    tray->show();
    return 1;
}

// Notifications come from the tray icon; without one, returns 0.
int neo_qt_notify(const char *title, const char *text) {
    if (!tray || !tray->isVisible()) return 0;
    tray->showMessage(QString::fromUtf8(title), QString::fromUtf8(text));
    return 1;
}

int neo_qt_dark(void) { return QApplication::palette().color(QPalette::Window).lightness() < 128; }

void neo_qt_set_text(int id, const char *text) {
    Quiet quiet;
    QWidget *widget = find(id);
    QString value = QString::fromUtf8(text);
    switch (kind_of(id)) {
    case LABEL: static_cast<QLabel *>(widget)->setText(value); break;
    case BUTTON:
    case CHECK_BOX:
    case RADIO_BUTTON: static_cast<QAbstractButton *>(widget)->setText(value); break;
    case LINK: static_cast<QAbstractButton *>(widget)->setText(value); break;
    case TEXT_BOX: static_cast<QLineEdit *>(widget)->setText(value); break;
    case TEXT_AREA: static_cast<QPlainTextEdit *>(widget)->setPlainText(value); break;
    case GROUP_BOX: static_cast<QGroupBox *>(widget)->setTitle(value); break;
    case FILE_PICKER: pickers[id]->setText(value); break;
    case NUMBER_BOX: {
        bool ok = false;
        double number = value.toDouble(&ok);
        if (ok) static_cast<QDoubleSpinBox *>(widget)->setValue(number);
        break;
    }
    case COMBO_BOX: {
        auto *combo = static_cast<QComboBox *>(widget);
        if (combo->isEditable()) combo->setEditText(value);
        else combo->setCurrentIndex(combo->findText(value));
        break;
    }
    case DATE_PICKER: {
        QDate date = QDate::fromString(value, "yyyy-M-d");
        if (date.isValid()) static_cast<QDateEdit *>(widget)->setDate(date);
        break;
    }
    case TIME_PICKER: {
        QTime time = QTime::fromString(value, "H:m");
        if (time.isValid()) static_cast<QTimeEdit *>(widget)->setTime(time);
        break;
    }
    default: break;
    }
}

const char *neo_qt_text(int id) {
    QWidget *widget = find(id);
    QString value;
    switch (kind_of(id)) {
    case LABEL: value = static_cast<QLabel *>(widget)->text(); break;
    case BUTTON:
    case CHECK_BOX:
    case RADIO_BUTTON: value = static_cast<QAbstractButton *>(widget)->text(); break;
    case LINK: value = static_cast<QAbstractButton *>(widget)->text(); break;
    case DATE_PICKER: value = static_cast<QDateEdit *>(widget)->date().toString("yyyy-MM-dd"); break;
    case TIME_PICKER: value = static_cast<QTimeEdit *>(widget)->time().toString("HH:mm"); break;
    case TEXT_BOX: value = static_cast<QLineEdit *>(widget)->text(); break;
    case TEXT_AREA: value = static_cast<QPlainTextEdit *>(widget)->toPlainText(); break;
    case GROUP_BOX: value = static_cast<QGroupBox *>(widget)->title(); break;
    case FILE_PICKER: value = pickers[id]->text(); break;
    case COMBO_BOX: value = static_cast<QComboBox *>(widget)->currentText(); break;
    case LIST_BOX: {
        auto *item = static_cast<QListWidget *>(widget)->currentItem();
        if (item) value = item->text();
        break;
    }
    case PROGRESS_BAR: value = QString::number(static_cast<QProgressBar *>(widget)->value()); break;
    case SLIDER: value = QString::number(static_cast<QSlider *>(widget)->value()); break;
    case NUMBER_BOX: {
        auto *spin = static_cast<QDoubleSpinBox *>(widget);
        value = QString::number(spin->value(), 'f', spin->decimals());
        break;
    }
    default: break;
    }
    text_result = value.toUtf8().toStdString();
    return text_result.c_str();
}

void neo_qt_set_number(int id, int prop, double value) {
    Quiet quiet;
    QWidget *widget = find(id);
    if (!widget) return;
    int kind = kind_of(id);
    int number = (int)value;
    switch (prop) {
    case CHECKED:
        if (auto *button = qobject_cast<QAbstractButton *>(widget)) button->setChecked(number != 0);
        break;
    case ENABLED: widget->setEnabled(number != 0); break;
    case VISIBLE: widget->setVisible(number != 0); break;
    case SCROLL_X:
    case SCROLL_Y:
        if (kind == SCROLL_BOX) {
            auto *area = static_cast<QScrollArea *>(widget);
            (prop == SCROLL_X ? area->horizontalScrollBar() : area->verticalScrollBar())->setValue(number);
        }
        break;
    case SELECTED:
        if (kind == COMBO_BOX) static_cast<QComboBox *>(widget)->setCurrentIndex(number);
        if (kind == LIST_BOX) static_cast<QListWidget *>(widget)->setCurrentRow(number);
        if (kind == TABS) static_cast<QTabWidget *>(widget)->setCurrentIndex(number);
        if (kind == TABLE) {
            auto *table = static_cast<QTableWidget *>(widget);
            table->clearSelection();
            // Without a current cell the first arrow key starts at the top.
            table->setCurrentCell(number, number < 0 ? -1 : 0);
            if (number >= 0) table->selectRow(number);
        }
        if (kind == TREE) {
            auto &all = tree_items[id];
            bool exists = number >= 0 && size_t(number) < all.size();
            static_cast<QTreeWidget *>(widget)->setCurrentItem(exists ? all[number] : nullptr);
        }
        break;
    case VALUE:
    case MIN:
    case MAX: {
        if (kind == PROGRESS_BAR && static_cast<QProgressBar *>(widget)->maximum() == 0 &&
            widget->property("neolove_range").isValid())
            break;
        QProgressBar *progress = kind == PROGRESS_BAR ? static_cast<QProgressBar *>(widget) : nullptr;
        QAbstractSlider *slider = kind == SLIDER ? static_cast<QAbstractSlider *>(widget) : nullptr;
        QDoubleSpinBox *spin = kind == NUMBER_BOX ? static_cast<QDoubleSpinBox *>(widget) : nullptr;
        if (prop == VALUE) {
            if (progress) progress->setValue(number);
            if (slider) slider->setValue(number);
            if (spin) spin->setValue(value);
        } else if (prop == MIN) {
            if (progress) progress->setMinimum(number);
            if (slider) slider->setMinimum(number);
            if (spin) spin->setMinimum(value);
        } else {
            if (progress) progress->setMaximum(number);
            if (slider) slider->setMaximum(number);
            if (spin) spin->setMaximum(value);
        }
        break;
    }
    default: break;
    }
}

double neo_qt_number(int id, int prop) {
    QWidget *widget = find(id);
    if (!widget) return 0;
    int kind = kind_of(id);
    switch (prop) {
    case CHECKED:
        if (auto *button = qobject_cast<QAbstractButton *>(widget)) return button->isChecked();
        return 0;
    case ENABLED: return widget->isEnabled();
    case VISIBLE: return !widget->isHidden();
    case SCROLL_X:
    case SCROLL_Y:
        if (kind != SCROLL_BOX) return 0;
        return (prop == SCROLL_X ? static_cast<QScrollArea *>(widget)->horizontalScrollBar()
                                 : static_cast<QScrollArea *>(widget)->verticalScrollBar())->value();
    case SELECTED:
        if (kind == COMBO_BOX) return static_cast<QComboBox *>(widget)->currentIndex();
        if (kind == LIST_BOX) return static_cast<QListWidget *>(widget)->currentRow();
        if (kind == TABS) return static_cast<QTabWidget *>(widget)->currentIndex();
        if (kind == TABLE) {
            auto rows = static_cast<QTableWidget *>(widget)->selectionModel()->selectedRows();
            return rows.isEmpty() ? -1 : rows.first().row();
        }
        if (kind == TREE) {
            auto &all = tree_items[id];
            auto *current = static_cast<QTreeWidget *>(widget)->currentItem();
            for (size_t i = 0; current && i < all.size(); ++i)
                if (all[i] == current) return double(i);
            return -1;
        }
        return -1;
    case VALUE:
        if (kind == PROGRESS_BAR) return static_cast<QProgressBar *>(widget)->value();
        if (kind == SLIDER) return static_cast<QSlider *>(widget)->value();
        if (kind == NUMBER_BOX) return static_cast<QDoubleSpinBox *>(widget)->value();
        return 0;
    case MIN:
        if (kind == PROGRESS_BAR) return static_cast<QProgressBar *>(widget)->minimum();
        if (kind == SLIDER) return static_cast<QSlider *>(widget)->minimum();
        if (kind == NUMBER_BOX) return static_cast<QDoubleSpinBox *>(widget)->minimum();
        return 0;
    case MAX:
        if (kind == PROGRESS_BAR) return static_cast<QProgressBar *>(widget)->maximum();
        if (kind == SLIDER) return static_cast<QSlider *>(widget)->maximum();
        if (kind == NUMBER_BOX) return static_cast<QDoubleSpinBox *>(widget)->maximum();
        return 0;
    default: return 0;
    }
}

// Render a (never shown) window with the desktop's real style into a PNG,
// for the designer's live preview. Returns 1 on success.
int neo_qt_snapshot(int index, const char *path, double *scale) {
    NeoWindow *window = window_at(index);
    if (!window) return 0;
    window->ensurePolished();
    window->arrange();
    for (auto &entry : controls) entry.second->ensurePolished();
    QPixmap image = window->grab();
    if (scale) *scale = image.devicePixelRatio();
    return image.save(QString::fromUtf8(path), "PNG") ? 1 : 0;
}

// Act as if the user clicked a button, check box or radio button.
void neo_qt_click(int id) {
    if (auto *button = qobject_cast<QAbstractButton *>(find(id))) button->click();
}

void neo_qt_set_title(int index, const char *title) {
    if (NeoWindow *window = window_at(index)) window->setWindowTitle(QString::fromUtf8(title));
}

void neo_qt_message_box(const char *title, const char *text) {
    QWidget *owner = QApplication::activeWindow();
    if (!owner) owner = window_at(0);
    QMessageBox::information(owner, QString::fromUtf8(title), QString::fromUtf8(text));
}

static QWidget *dialog_owner() {
    QWidget *owner = QApplication::activeWindow();
    return owner ? owner : window_at(0);
}

// kind: 0 open one file, 1 open several, 2 save, 3 pick a folder. `filter` is
// Qt's "Images (*.png *.jpg);;Text (*.txt)". Returns the chosen paths joined
// by '\n', or NULL when the user cancels.
const char *neo_qt_file_dialog(int kind, const char *title, const char *folder, const char *filter) {
    QString caption = QString::fromUtf8(title);
    QString start = QString::fromUtf8(folder);
    QString filters = QString::fromUtf8(filter);
    QStringList chosen;
    switch (kind) {
    case 0: {
        QString path = QFileDialog::getOpenFileName(dialog_owner(), caption, start, filters);
        if (!path.isEmpty()) chosen << path;
        break;
    }
    case 1: chosen = QFileDialog::getOpenFileNames(dialog_owner(), caption, start, filters); break;
    case 2: {
        QString path = QFileDialog::getSaveFileName(dialog_owner(), caption, start, filters);
        if (!path.isEmpty()) chosen << path;
        break;
    }
    default: {
        QString path = QFileDialog::getExistingDirectory(dialog_owner(), caption, start);
        if (!path.isEmpty()) chosen << path;
        break;
    }
    }
    if (chosen.isEmpty()) return nullptr;
    text_result = chosen.join(QChar('\n')).toUtf8().toStdString();
    return text_result.c_str();
}

int neo_qt_confirm(const char *title, const char *text) {
    return QMessageBox::question(dialog_owner(), QString::fromUtf8(title), QString::fromUtf8(text),
                                 QMessageBox::Yes | QMessageBox::No, QMessageBox::Yes) == QMessageBox::Yes;
}

// Colors are 0xRRGGBBAA. Returns 1 and writes `out` when the user picks one.
int neo_qt_pick_color(const char *title, unsigned int initial, unsigned int *out) {
    QColor start((initial >> 24) & 0xff, (initial >> 16) & 0xff, (initial >> 8) & 0xff, initial & 0xff);
    QColor color = QColorDialog::getColor(start, dialog_owner(), QString::fromUtf8(title));
    if (!color.isValid()) return 0;
    *out = ((unsigned)color.red() << 24) | ((unsigned)color.green() << 16) | ((unsigned)color.blue() << 8) | (unsigned)color.alpha();
    return 1;
}

int neo_qt_run(neo_qt_event_fn event, void *context, int tick_ms) {
    NeoWindow *window = window_at(0);
    if (!app || !window) return 1;
    callback = event;
    callback_context = context;
    auto *timer = new QTimer(window);
    QObject::connect(timer, &QTimer::timeout, [] { emit_event(TIMER_ID, TICK); });
    timer->start(tick_ms);
    window->show();
    window->arrange();
    int result = app->exec();
    callback = nullptr;
    callback_context = nullptr;
    return result;
}

void neo_qt_quit(void) {
    // quit() would ask every window again whether it may close.
    if (app) QCoreApplication::exit(0);
}

} // extern "C"
