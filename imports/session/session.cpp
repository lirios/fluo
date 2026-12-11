// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include "session.h"

#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QLoggingCategory>

using namespace Qt::StringLiterals;

Q_STATIC_LOGGING_CATEGORY(lcSession, "fluo.session")

namespace {

const QString managerService = u"io.liri.Fluo.SessionManager"_s;
const QString managerPath = u"/io/liri/Fluo/SessionManager"_s;
const QString launcherService = u"io.liri.Fluo.Launcher"_s;
const QString launcherPath = u"/io/liri/Fluo/Launcher"_s;

const QString login1Service = u"org.freedesktop.login1"_s;
const QString login1Path = u"/org/freedesktop/login1"_s;
const QString login1Manager = u"org.freedesktop.login1.Manager"_s;
const QString login1Session = u"org.freedesktop.login1.Session"_s;

// Less than logind waits for delay inhibitors by default
constexpr auto sleepTimeout = std::chrono::seconds(2);

} // namespace

Session::Session(QObject *parent)
    : QObject(parent)
    , m_sessionBus(QDBusConnection::sessionBus())
    , m_systemBus(QDBusConnection::systemBus())
    , m_watcher(new QDBusServiceWatcher(this))
{
    m_watcher->setConnection(m_sessionBus);
    m_watcher->setWatchedServices({managerService, launcherService});
    m_watcher->setWatchMode(QDBusServiceWatcher::WatchForOwnerChange);
    connect(m_watcher, &QDBusServiceWatcher::serviceOwnerChanged, this,
            [this](const QString &name, const QString &, const QString &newOwner) {
                if (name == managerService)
                    setCanLogout(!newOwner.isEmpty());
                else if (name == launcherService)
                    setCanLaunch(!newOwner.isEmpty());
            });
    checkService(managerService);
    checkService(launcherService);

    m_sleepTimeout.setSingleShot(true);
    m_sleepTimeout.setInterval(sleepTimeout);
    connect(&m_sleepTimeout, &QTimer::timeout, this, [this] {
        qCWarning(lcSession, "The screen did not lock in time, letting the system sleep");
        releaseSleepInhibitor();
    });

    const QString sessionId = qEnvironmentVariable("XDG_SESSION_ID");
    if (!sessionId.isEmpty())
        resolveLoginSession(sessionId);
}

bool Session::canLogout() const
{
    return m_canLogout;
}

bool Session::canLaunch() const
{
    return m_canLaunch;
}

bool Session::isLoginAvailable() const
{
    return !m_sessionPath.isEmpty();
}

bool Session::lockedHint() const
{
    return m_lockedHint;
}

void Session::setLockedHint(bool locked)
{
    if (m_lockedHint == locked)
        return;
    m_lockedHint = locked;
    Q_EMIT lockedHintChanged();
    sendLockedHint();
    if (locked && m_preparingForSleep)
        releaseSleepInhibitor();
}

void Session::logout()
{
    auto message = QDBusMessage::createMethodCall(managerService, managerPath, managerService,
                                                  u"Logout"_s);
    auto *watcher = new QDBusPendingCallWatcher(m_sessionBus.asyncCall(message), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [](QDBusPendingCallWatcher *finished) {
                finished->deleteLater();
                QDBusPendingReply<> reply = *finished;
                if (reply.isError())
                    qCWarning(lcSession, "Could not log out: %s",
                              qPrintable(reply.error().message()));
            });
}

void Session::launchApplication(const QString &appId, const QStringList &uris)
{
    callLauncher(u"LaunchApplication"_s, appId, {appId, uris});
}

void Session::launchAction(const QString &appId, const QString &actionId)
{
    callLauncher(u"LaunchAction"_s, appId, {appId, actionId});
}

void Session::callLauncher(const QString &method, const QString &appId,
                           const QVariantList &arguments)
{
    auto message =
            QDBusMessage::createMethodCall(launcherService, launcherPath, launcherService, method);
    message.setArguments(arguments);
    auto *watcher = new QDBusPendingCallWatcher(m_sessionBus.asyncCall(message), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, appId](QDBusPendingCallWatcher *finished) {
                finished->deleteLater();
                QDBusPendingReply<> reply = *finished;
                if (reply.isError()) {
                    qCWarning(lcSession, "Could not start %s: %s", qPrintable(appId),
                              qPrintable(reply.error().message()));
                    Q_EMIT launchFailed(appId, reply.error().message());
                }
            });
}

void Session::setCanLogout(bool value)
{
    if (m_canLogout == value)
        return;
    m_canLogout = value;
    Q_EMIT canLogoutChanged();
}

void Session::setCanLaunch(bool value)
{
    if (m_canLaunch == value)
        return;
    m_canLaunch = value;
    Q_EMIT canLaunchChanged();
}

// The watcher only reports changes, so ask once
void Session::checkService(const QString &name)
{
    auto message = QDBusMessage::createMethodCall(u"org.freedesktop.DBus"_s,
                                                  u"/org/freedesktop/DBus"_s,
                                                  u"org.freedesktop.DBus"_s, u"NameHasOwner"_s);
    message.setArguments({name});
    auto *watcher = new QDBusPendingCallWatcher(m_sessionBus.asyncCall(message), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, name](QDBusPendingCallWatcher *finished) {
                finished->deleteLater();
                QDBusPendingReply<bool> reply = *finished;
                if (!reply.isValid())
                    return;
                if (name == managerService)
                    setCanLogout(reply.value());
                else
                    setCanLaunch(reply.value());
            });
}

void Session::resolveLoginSession(const QString &id)
{
    auto message = QDBusMessage::createMethodCall(login1Service, login1Path, login1Manager,
                                                  u"GetSession"_s);
    message.setArguments({id});
    auto *watcher = new QDBusPendingCallWatcher(m_systemBus.asyncCall(message), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this, id](QDBusPendingCallWatcher *finished) {
                finished->deleteLater();
                QDBusPendingReply<QDBusObjectPath> reply = *finished;
                if (!reply.isValid()) {
                    qCInfo(lcSession, "No login session %s in logind: %s", qPrintable(id),
                           qPrintable(reply.error().message()));
                    return;
                }
                m_sessionPath = reply.value().path();
                m_systemBus.connect(login1Service, m_sessionPath, login1Session, u"Lock"_s, this,
                                    SLOT(handleLock()));
                m_systemBus.connect(login1Service, m_sessionPath, login1Session, u"Unlock"_s,
                                    this, SLOT(handleUnlock()));
                m_systemBus.connect(login1Service, login1Path, login1Manager,
                                    u"PrepareForSleep"_s, this,
                                    SLOT(handlePrepareForSleep(bool)));
                takeSleepInhibitor();
                // The shell may have locked before logind answered
                if (m_lockedHint)
                    sendLockedHint();
                Q_EMIT loginAvailableChanged();
            });
}

void Session::sendLockedHint()
{
    if (m_sessionPath.isEmpty())
        return;
    auto message = QDBusMessage::createMethodCall(login1Service, m_sessionPath, login1Session,
                                                  u"SetLockedHint"_s);
    message.setArguments({m_lockedHint});
    auto *watcher = new QDBusPendingCallWatcher(m_systemBus.asyncCall(message), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [](QDBusPendingCallWatcher *finished) {
                finished->deleteLater();
                QDBusPendingReply<> reply = *finished;
                if (reply.isError())
                    qCWarning(lcSession, "Could not set the locked hint: %s",
                              qPrintable(reply.error().message()));
            });
}

void Session::takeSleepInhibitor()
{
    if (m_sleepInhibitor.isValid())
        return;
    auto message = QDBusMessage::createMethodCall(login1Service, login1Path, login1Manager,
                                                  u"Inhibit"_s);
    message.setArguments({u"sleep"_s, u"Fluo/Sleep"_s, u"Fluo locks the screen before sleep"_s,
                          u"delay"_s});
    auto *watcher = new QDBusPendingCallWatcher(m_systemBus.asyncCall(message), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
            [this](QDBusPendingCallWatcher *finished) {
                finished->deleteLater();
                QDBusPendingReply<QDBusUnixFileDescriptor> reply = *finished;
                if (!reply.isValid()) {
                    qCWarning(lcSession, "Could not delay sleep: %s",
                              qPrintable(reply.error().message()));
                    return;
                }
                // Too late if the system already began to sleep
                if (!m_preparingForSleep)
                    m_sleepInhibitor = reply.value();
            });
}

void Session::releaseSleepInhibitor()
{
    m_sleepTimeout.stop();
    m_sleepInhibitor = QDBusUnixFileDescriptor();
}

void Session::handleLock()
{
    Q_EMIT lockRequested();
}

void Session::handleUnlock()
{
    Q_EMIT unlockRequested();
}

void Session::handlePrepareForSleep(bool start)
{
    m_preparingForSleep = start;
    if (!start) {
        m_sleepTimeout.stop();
        takeSleepInhibitor();
        return;
    }
    Q_EMIT lockRequested();
    if (m_lockedHint)
        releaseSleepInhibitor();
    else
        m_sleepTimeout.start();
}
