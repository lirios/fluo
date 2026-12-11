// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusUnixFileDescriptor>
#include <QDBusVirtualObject>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QSignalSpy>
#include <QTest>

#include <memory>

#include <sys/socket.h>
#include <unistd.h>

using namespace Qt::StringLiterals;

namespace {

const QString sessionPath = u"/org/freedesktop/login1/session/_31"_s;

// Whether the peer of a socket still holds its end
bool peerHolds(int fd)
{
    char byte;
    return ::recv(fd, &byte, 1, MSG_PEEK | MSG_DONTWAIT) < 0 && errno == EAGAIN;
}

} // namespace

// Just enough of fluo-session and systemd-logind for the tests
class FakeServices : public QDBusVirtualObject
{
public:
    QString introspect(const QString &) const override { return QString(); }

    bool handleMessage(const QDBusMessage &message, const QDBusConnection &connection) override
    {
        const QString member = message.member();
        QVariantList result;

        if (member == "Logout"_L1) {
            calls << member;
        } else if (member == "LaunchApplication"_L1 || member == "LaunchAction"_L1) {
            const QVariantList args = message.arguments();
            const QString appId = args.value(0).toString();
            if (appId == "org.example.Missing"_L1) {
                connection.send(message.createErrorReply(
                        u"io.liri.Fluo.Launcher.Error.NotFound"_s, u"No such application"_s));
                return true;
            }
            QString call = member + u' ' + appId;
            const QVariant last = args.value(1);
            call += u' ' + (last.canConvert<QStringList>() ? last.toStringList().join(u',')
                                                           : last.toString());
            calls << call;
        } else if (member == "GetSession"_L1) {
            if (message.arguments().value(0).toString() != "1"_L1) {
                connection.send(message.createErrorReply(QDBusError::InvalidArgs,
                                                         u"No such session"_s));
                return true;
            }
            result << QVariant::fromValue(QDBusObjectPath(sessionPath));
        } else if (member == "Inhibit"_L1) {
            const QVariantList args = message.arguments();
            calls << u"Inhibit %1 %2"_s.arg(args.value(0).toString(), args.value(3).toString());
            int fds[2];
            if (::socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, fds) != 0)
                return false;
            inhibitors << fds[0];
            result << QVariant::fromValue(QDBusUnixFileDescriptor(fds[1]));
            ::close(fds[1]);
        } else if (member == "SetLockedHint"_L1) {
            calls << u"SetLockedHint %1"_s.arg(message.arguments().value(0).toBool() ? "true"_L1 : "false"_L1);
        } else {
            connection.send(message.createErrorReply(QDBusError::UnknownMethod, member));
            return true;
        }
        connection.send(message.createReply(result));
        return true;
    }

    QStringList calls;
    // Our ends of the inhibitors handed out
    QList<int> inhibitors;
};

class TestSession : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase()
    {
        m_bus = QDBusConnection::connectToBus(qEnvironmentVariable("DBUS_SYSTEM_BUS_ADDRESS"),
                                              u"fake"_s);
        QVERIFY(m_bus.isConnected());
        QVERIFY(m_bus.registerVirtualObject(u"/io/liri/Fluo"_s, &m_fake,
                                            QDBusConnection::SubPath));
        QVERIFY(m_bus.registerVirtualObject(u"/org/freedesktop/login1"_s, &m_fake,
                                            QDBusConnection::SubPath));
        QVERIFY2(m_bus.registerService(u"org.freedesktop.login1"_s), "Run this test with ctest");

        qputenv("XDG_SESSION_ID", "1");
        m_session = createSession(m_engine, m_root);
        QVERIFY(m_session);
        QTRY_VERIFY(m_session->property("loginAvailable").toBool());
    }

    void followsFluoSession()
    {
        QVERIFY(!m_session->property("canLogout").toBool());
        QVERIFY(!m_session->property("canLaunch").toBool());

        QVERIFY(m_bus.registerService(u"io.liri.Fluo.SessionManager"_s));
        QVERIFY(m_bus.registerService(u"io.liri.Fluo.Launcher"_s));
        QTRY_VERIFY(m_session->property("canLogout").toBool());
        QTRY_VERIFY(m_session->property("canLaunch").toBool());

        QVERIFY(QMetaObject::invokeMethod(m_session, "logout"));
        QTRY_VERIFY(m_fake.calls.contains(u"Logout"_s));
    }

    void launchesApplications()
    {
        QSignalSpy failed(m_session, SIGNAL(launchFailed(QString, QString)));
        QVERIFY(QMetaObject::invokeMethod(m_session, "launchApplication",
                                          Q_ARG(QString, u"org.example.App"_s),
                                          Q_ARG(QStringList, {u"file:///tmp/a"_s})));
        QVERIFY(QMetaObject::invokeMethod(m_session, "launchAction",
                                          Q_ARG(QString, u"org.example.App"_s),
                                          Q_ARG(QString, u"new-window"_s)));
        QTRY_VERIFY(m_fake.calls.contains(u"LaunchApplication org.example.App file:///tmp/a"_s));
        QTRY_VERIFY(m_fake.calls.contains(u"LaunchAction org.example.App new-window"_s));

        QVERIFY(QMetaObject::invokeMethod(m_session, "launchApplication",
                                          Q_ARG(QString, u"org.example.Missing"_s),
                                          Q_ARG(QStringList, {})));
        QTRY_COMPARE(failed.count(), 1);
        QCOMPARE(failed.first().at(0).toString(), u"org.example.Missing"_s);
    }

    void relaysLockAndUnlock()
    {
        QSignalSpy lock(m_session, SIGNAL(lockRequested()));
        QSignalSpy unlock(m_session, SIGNAL(unlockRequested()));
        emitSignal(sessionPath, u"org.freedesktop.login1.Session"_s, u"Lock"_s);
        QTRY_COMPARE(lock.count(), 1);
        emitSignal(sessionPath, u"org.freedesktop.login1.Session"_s, u"Unlock"_s);
        QTRY_COMPARE(unlock.count(), 1);
    }

    void reportsTheLockedHint()
    {
        QVERIFY(m_session->setProperty("lockedHint", true));
        QTRY_VERIFY(m_fake.calls.contains(u"SetLockedHint true"_s));
        QVERIFY(m_session->setProperty("lockedHint", false));
        QTRY_VERIFY(m_fake.calls.contains(u"SetLockedHint false"_s));
    }

    void locksBeforeSleep()
    {
        // Unlocked, whatever the tests before left behind
        QVERIFY(m_session->setProperty("lockedHint", false));
        QTRY_VERIFY(m_fake.calls.contains(u"Inhibit sleep delay"_s));
        QTRY_VERIFY(peerHolds(m_fake.inhibitors.last()));

        // Sleep waits for the lock screen
        QSignalSpy lock(m_session, SIGNAL(lockRequested()));
        emitSignal(u"/org/freedesktop/login1"_s, u"org.freedesktop.login1.Manager"_s,
                   u"PrepareForSleep"_s, {true});
        QTRY_COMPARE(lock.count(), 1);
        QVERIFY(peerHolds(m_fake.inhibitors.last()));
        QVERIFY(m_session->setProperty("lockedHint", true));
        QTRY_VERIFY(!peerHolds(m_fake.inhibitors.last()));

        // After waking up, the next sleep is delayed again
        const auto taken = m_fake.inhibitors.size();
        emitSignal(u"/org/freedesktop/login1"_s, u"org.freedesktop.login1.Manager"_s,
                   u"PrepareForSleep"_s, {false});
        QTRY_COMPARE(m_fake.inhibitors.size(), taken + 1);
        QTRY_VERIFY(peerHolds(m_fake.inhibitors.last()));

        // A lock screen that does not show up does not keep the system awake
        QVERIFY(m_session->setProperty("lockedHint", false));
        emitSignal(u"/org/freedesktop/login1"_s, u"org.freedesktop.login1.Manager"_s,
                   u"PrepareForSleep"_s, {true});
        QTRY_COMPARE(lock.count(), 2);
        QVERIFY(peerHolds(m_fake.inhibitors.last()));
        QTRY_VERIFY_WITH_TIMEOUT(!peerHolds(m_fake.inhibitors.last()), 5000);
    }

    void withoutLoginSessionLeavesLogindAlone()
    {
        qunsetenv("XDG_SESSION_ID");
        const auto calls = m_fake.calls.size();
        QQmlEngine engine;
        std::unique_ptr<QObject> root;
        QObject *session = createSession(engine, root);
        QVERIFY(session);
        QTest::qWait(200);
        QVERIFY(!session->property("loginAvailable").toBool());
        QCOMPARE(m_fake.calls.size(), calls);
    }

private:
    QObject *createSession(QQmlEngine &engine, std::unique_ptr<QObject> &root)
    {
        engine.addImportPath(QStringLiteral(FLUO_QML_DIR));
        QQmlComponent component(&engine);
        component.setData(R"(
            import QtQml
            import Fluo.Session

            QtObject {
                readonly property var session: Session
            }
        )", QUrl());
        root.reset(component.create());
        if (!root) {
            qWarning() << component.errorString();
            return nullptr;
        }
        return root->property("session").value<QObject *>();
    }

    void emitSignal(const QString &path, const QString &interface, const QString &name,
                    const QVariantList &arguments = {})
    {
        auto message = QDBusMessage::createSignal(path, interface, name);
        message.setArguments(arguments);
        QVERIFY(m_bus.send(message));
    }

    FakeServices m_fake;
    QDBusConnection m_bus{QString()};
    QQmlEngine m_engine;
    std::unique_ptr<QObject> m_root;
    QObject *m_session = nullptr;
};

QTEST_GUILESS_MAIN(TestSession)

#include "tst_session.moc"
