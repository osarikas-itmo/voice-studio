#include <QApplication>
#include <QDesktopServices>
#include <QFileDialog>
#include <QFileInfo>
#include <QIcon>
#include <QMessageBox>
#include <QStandardPaths>
#include <QTimer>
#include <cstdio>
#include <QUrl>
#include <QWebEngineDownloadRequest>
#include <QWebEnginePage>
#include <QWebEngineProfile>
#include <QWebEngineSettings>
#include <QWebEngineView>

class StudioPage final : public QWebEnginePage {
public:
    StudioPage(QWebEngineProfile *profile, QUrl origin, QObject *parent)
        : QWebEnginePage(profile, parent), origin_(std::move(origin)) {}

protected:
    bool acceptNavigationRequest(const QUrl &url, NavigationType type, bool mainFrame) override {
        if (url.scheme() == origin_.scheme() && url.host() == origin_.host() && url.port() == origin_.port())
            return true;
        if (mainFrame && type == NavigationTypeLinkClicked && url.scheme() == QStringLiteral("https"))
            QDesktopServices::openUrl(url);
        return false;
    }

private:
    QUrl origin_;
};

extern "C" int studio_desktop_should_quit();

extern "C" int studio_window(const char *url, const char *storage, const char *icon) {
    int argc = 1;
    char name[] = "voice-studio";
    char *argv[] = {name, nullptr};
    QApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("Voice Studio"));
    app.setDesktopFileName(QStringLiteral("voice-studio"));
    app.setWindowIcon(QIcon(QString::fromUtf8(icon)));

    const QUrl origin(QString::fromUtf8(url));
    QWebEngineProfile profile(QStringLiteral("voice-studio"));
    const QString location = QString::fromUtf8(storage);
    profile.setPersistentStoragePath(location + QStringLiteral("/profile"));
    profile.setCachePath(location + QStringLiteral("/cache"));
    profile.settings()->setAttribute(QWebEngineSettings::LocalContentCanAccessRemoteUrls, false);
    profile.settings()->setAttribute(QWebEngineSettings::PlaybackRequiresUserGesture, false);

    QWebEngineView view;
    auto *page = new StudioPage(&profile, origin, &view);
    page->settings()->setAttribute(QWebEngineSettings::JavascriptCanOpenWindows, false);
    view.setPage(page);
    view.setContextMenuPolicy(Qt::NoContextMenu);
    QObject::connect(&profile, &QWebEngineProfile::downloadRequested, &view,
        [&view](QWebEngineDownloadRequest *download) {
            const QString suggested = QStandardPaths::writableLocation(QStandardPaths::DownloadLocation)
                + QStringLiteral("/") + download->suggestedFileName();
            const QString filename = QFileDialog::getSaveFileName(&view, QStringLiteral("Экспорт аудио или таймингов"), suggested);
            if (filename.isEmpty()) { download->cancel(); return; }
            const QFileInfo target(filename);
            download->setDownloadDirectory(target.absolutePath());
            download->setDownloadFileName(target.fileName());
            download->accept();
        });
    QObject::connect(&view, &QWebEngineView::loadFinished, &view, [&view](bool ok) {
        if (!ok) {
            view.setWindowTitle(QStringLiteral("Voice Studio · ошибка загрузки"));
            std::fputs("Voice Studio: Qt WebEngine не загрузил локальный интерфейс.\n", stderr);
        }
    });
    view.setWindowTitle(QStringLiteral("Voice Studio"));
    view.resize(1390, 900);
    view.setMinimumSize(760, 550);
    view.setUrl(origin);
    view.show();
    QTimer shutdownTimer;
    QObject::connect(&shutdownTimer, &QTimer::timeout, &app, [&app] {
        if (studio_desktop_should_quit()) app.quit();
    });
    shutdownTimer.start(180);
    return app.exec();
}
