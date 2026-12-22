// Qt Widgets backend for NeoLOVE Native projects on Linux.
//
// build.rs compiles this file into a small shared library that the engine
// embeds and loads with dlopen only when a Native project runs, so the engine
// itself never depends on Qt. Every entry point is a plain C function; control
// ids and property/event codes match src/native_app/mod.rs.

#include <QApplication>
#include <QCheckBox>
#include <QColorDialog>
#include <QComboBox>
#include <QHBoxLayout>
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
#include <QProgressBar>
#include <QPushButton>
#include <QRadioButton>
#include <QSlider>
#include <QSpinBox>
#include <QStyleFactory>
#include <QTimer>
#include <QWidget>

#include <map>
#include <string>

extern "C" {
typedef void (*neo_qt_event_fn)(void *context, int control, int event, double x, double y);
}

namespace {

enum Kind {
    LABEL, BUTTON, TEXT_BOX, TEXT_AREA, CHECK_BOX, RADIO_BUTTON, COMBO_BOX,
    LIST_BOX, PROGRESS_BAR, SLIDER, NUMBER_BOX, GROUP_BOX, IMAGE, CANVAS, PANEL,
    SCROLL_BOX, FILE_PICKER
};
enum Prop { CHECKED, VALUE, MIN, MAX, SELECTED, ENABLED, VISIBLE, SCROLL_X, SCROLL_Y };
enum Event { CLICK, CHANGE, TICK, CLOSE, MOUSE_DOWN, MOUSE_MOVE, MOUSE_UP };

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

void emit_event(int id, int event, double x = 0, double y = 0) {
    if (!suppress && callback) callback(callback_context, id, event, x, y);
}

// A form's window. Closing the main window ends the app; closing another
// form only hides it (the script can open it again) and reports "close".
class NeoWindow : public QWidget {
public:
    NeoWindow(int index, QWidget *owner)
        : QWidget(owner, owner ? Qt::Dialog : Qt::Window), index(index) {}
    int index;

protected:
    void closeEvent(QCloseEvent *event) override {
        emit_event(index, CLOSE);
        if (index == 0) {
            event->accept();
            if (app) app->quit();
        } else {
            event->ignore();
            hide();
        }
    }
};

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
    static QPointF where(QMouseEvent *event) {
#if QT_VERSION >= QT_VERSION_CHECK(6, 0, 0)
        return event->position();
#else
        return event->localPos();
#endif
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
    // Hidden dialogs must not keep the app alive once the main window closes.
    QApplication::setQuitOnLastWindowClosed(false);
    return 1;
}

// Create form window `index` (0 is the main window), hidden.
int neo_qt_add_window(int index, const char *title, int width, int height, int resizable) {
    if (!app || window_at(index)) return 0;
    auto *window = new NeoWindow(index, index == 0 ? nullptr : window_at(0));
    window->setWindowTitle(QString::fromUtf8(title));
    if (resizable) {
        window->resize(width, height);
    } else {
        window->setFixedSize(width, height);
    }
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
    if (window->isHidden()) {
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
    QWidget *window = form;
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
        QObject::connect(control, &QListWidget::currentRowChanged,
                         [id](int) { emit_event(id, CHANGE); });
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
        auto *control = new QSpinBox(window);
        control->setRange((int)minimum, (int)maximum);
        control->setValue((int)value);
        QObject::connect(control, QOverload<int>::of(&QSpinBox::valueChanged),
                         [id](int) { emit_event(id, CHANGE); });
        widget = control;
        break;
    }
    case GROUP_BOX: {
        auto *control = new QGroupBox(label, window);
        // Its contents are sibling widgets on top of it; let clicks reach them.
        control->setAttribute(Qt::WA_TransparentForMouseEvents);
        widget = control;
        break;
    }
    case PANEL: {
        auto *control = new QFrame(window);
        control->setFrameShape(checked ? QFrame::StyledPanel : QFrame::NoFrame);
        control->setAttribute(Qt::WA_TransparentForMouseEvents);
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
        widget = control;
        break;
    }
    case IMAGE:
    case CANVAS:
        widget = new NeoBitmap(id, kind == CANVAS, window);
        break;
    default:
        return 0;
    }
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
    widget->hide();
    widget->deleteLater();
}

void neo_qt_set_content_size(int id, int width, int height) {
    auto found = contents.find(id);
    if (found != contents.end()) found->second->resize(width < 1 ? 1 : width, height < 1 ? 1 : height);
}

void neo_qt_set_rect(int id, int x, int y, int width, int height) {
    if (QWidget *widget = find(id)) widget->setGeometry(x, y, width, height);
}

// Show `width` x `height` RGBA pixels in an Image or Canvas control.
void neo_qt_set_image(int id, const unsigned char *rgba, int width, int height) {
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
    }
}

void neo_qt_set_text(int id, const char *text) {
    Quiet quiet;
    QWidget *widget = find(id);
    QString value = QString::fromUtf8(text);
    switch (kind_of(id)) {
    case LABEL: static_cast<QLabel *>(widget)->setText(value); break;
    case BUTTON:
    case CHECK_BOX:
    case RADIO_BUTTON: static_cast<QAbstractButton *>(widget)->setText(value); break;
    case TEXT_BOX: static_cast<QLineEdit *>(widget)->setText(value); break;
    case TEXT_AREA: static_cast<QPlainTextEdit *>(widget)->setPlainText(value); break;
    case GROUP_BOX: static_cast<QGroupBox *>(widget)->setTitle(value); break;
    case FILE_PICKER: pickers[id]->setText(value); break;
    case NUMBER_BOX: {
        bool ok = false;
        int number = value.toInt(&ok);
        if (ok) static_cast<QSpinBox *>(widget)->setValue(number);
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
    case NUMBER_BOX: value = QString::number(static_cast<QSpinBox *>(widget)->value()); break;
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
        break;
    case VALUE:
    case MIN:
    case MAX: {
        QProgressBar *progress = kind == PROGRESS_BAR ? static_cast<QProgressBar *>(widget) : nullptr;
        QAbstractSlider *slider = kind == SLIDER ? static_cast<QAbstractSlider *>(widget) : nullptr;
        QSpinBox *spin = kind == NUMBER_BOX ? static_cast<QSpinBox *>(widget) : nullptr;
        if (prop == VALUE) {
            if (progress) progress->setValue(number);
            if (slider) slider->setValue(number);
            if (spin) spin->setValue(number);
        } else if (prop == MIN) {
            if (progress) progress->setMinimum(number);
            if (slider) slider->setMinimum(number);
            if (spin) spin->setMinimum(number);
        } else {
            if (progress) progress->setMaximum(number);
            if (slider) slider->setMaximum(number);
            if (spin) spin->setMaximum(number);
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
        return -1;
    case VALUE:
        if (kind == PROGRESS_BAR) return static_cast<QProgressBar *>(widget)->value();
        if (kind == SLIDER) return static_cast<QSlider *>(widget)->value();
        if (kind == NUMBER_BOX) return static_cast<QSpinBox *>(widget)->value();
        return 0;
    case MIN:
        if (kind == PROGRESS_BAR) return static_cast<QProgressBar *>(widget)->minimum();
        if (kind == SLIDER) return static_cast<QSlider *>(widget)->minimum();
        if (kind == NUMBER_BOX) return static_cast<QSpinBox *>(widget)->minimum();
        return 0;
    case MAX:
        if (kind == PROGRESS_BAR) return static_cast<QProgressBar *>(widget)->maximum();
        if (kind == SLIDER) return static_cast<QSlider *>(widget)->maximum();
        if (kind == NUMBER_BOX) return static_cast<QSpinBox *>(widget)->maximum();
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
    QObject::connect(timer, &QTimer::timeout, [] { emit_event(-1, TICK); });
    timer->start(tick_ms);
    window->show();
    int result = app->exec();
    callback = nullptr;
    callback_context = nullptr;
    return result;
}

void neo_qt_quit(void) {
    if (app) app->quit();
}

} // extern "C"
