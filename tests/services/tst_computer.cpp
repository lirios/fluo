// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusVirtualObject>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QSignalSpy>
#include <QTest>

#include <memory>

using namespace Qt::StringLiterals;

// Just enough of systemd-logind and UPower for the tests
class FakeDaemon : public QDBusVirtualObject
{
public:
    QString introspect(const QString &) const override { return QString(); }

    bool handleMessage(const QDBusMessage &message, const QDBusConnection &connection) override
    {
        const QString member = message.member();
        QVariantList result;

        if (message.path() == "/org/freedesktop/UPower"_L1) {
            if (member == "GetAll"_L1)
                result << QVariantMap{{u"OnBattery"_s, true},
                                      {u"LidIsPresent"_s, true},
                                      {u"LidIsClosed"_s, false}};
        } else if (member == "CanPowerOff"_L1 || member == "CanReboot"_L1) {
            result << u"yes"_s;
        } else if (member == "CanSuspend"_L1) {
            result << u"challenge"_s;
        } else if (member == "CanHibernate"_L1) {
            result << u"na"_s;
        } else if (member == "CanHybridSleep"_L1) {
            result << u"no"_s;
        } else if (member == "Suspend"_L1) {
            calls << member;
        } else if (member == "Reboot"_L1) {
            connection.send(message.createErrorReply(
                u"org.freedesktop.DBus.Error.AccessDenied"_s, u"Not allowed"_s));
            return true;
        } else {
            connection.send(message.createErrorReply(QDBusError::UnknownMethod, member));
            return true;
        }
        connection.send(message.createReply(result));
        return true;
    }

    QStringList calls;
};

class TestComputer : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase()
    {
        auto bus = QDBusConnection::connectToBus(qEnvironmentVariable("DBUS_SYSTEM_BUS_ADDRESS"),
                                                 u"fake"_s);
        QVERIFY(bus.isConnected());
        QVERIFY(bus.registerVirtualObject(u"/org/freedesktop/login1"_s, &m_fake,
                                          QDBusConnection::SubPath));
        QVERIFY(bus.registerVirtualObject(u"/org/freedesktop/UPower"_s, &m_fake,
                                          QDBusConnection::SubPath));
        QVERIFY2(bus.registerService(u"org.freedesktop.login1"_s), "Run this test with ctest");
        QVERIFY(bus.registerService(u"org.freedesktop.UPower"_s));

        m_engine.addImportPath(QStringLiteral(FLUO_QML_DIR));
        QQmlComponent component(&m_engine);
        component.setData(R"(
            import QtQml
            import Fluo.Services.Computer

            QtObject {
                readonly property var computer: Computer
            }
        )", QUrl());
        m_root.reset(component.create());
        QVERIFY2(m_root, qPrintable(component.errorString()));
        m_computer = m_root->property("computer").value<QObject *>();
        QVERIFY(m_computer);
        QTRY_VERIFY(m_computer->property("login1Available").toBool());
        QTRY_VERIFY(m_computer->property("upowerAvailable").toBool());
    }

    void readsCapabilities()
    {
        QTRY_VERIFY(m_computer->property("canPowerOff").toBool());
        QVERIFY(m_computer->property("canReboot").toBool());
        // A challenge means the user can authenticate
        QTRY_VERIFY(m_computer->property("canSuspend").toBool());
        QVERIFY(!m_computer->property("canHibernate").toBool());
        QVERIFY(!m_computer->property("canHybridSleep").toBool());
    }

    void readsPowerState()
    {
        QTRY_COMPARE(m_computer->property("powerSource").toInt(), 1);
        QVERIFY(m_computer->property("lidPresent").toBool());
        QVERIFY(!m_computer->property("lidClosed").toBool());
    }

    void performsActions()
    {
        QVERIFY(QMetaObject::invokeMethod(m_computer, "suspend"));
        QTRY_COMPARE(m_fake.calls, QStringList{u"Suspend"_s});
    }

    void reportsErrors()
    {
        QSignalSpy spy(m_computer, SIGNAL(requestFailed(QString, QString, QString)));
        QVERIFY(QMetaObject::invokeMethod(m_computer, "reboot"));
        QTRY_COMPARE(spy.count(), 1);
        QCOMPARE(spy.first().at(0).toString(), u"Reboot"_s);
        QCOMPARE(spy.first().at(1).toString(), u"org.freedesktop.DBus.Error.AccessDenied"_s);
    }

private:
    FakeDaemon m_fake;
    QQmlEngine m_engine;
    std::unique_ptr<QObject> m_root;
    QObject *m_computer = nullptr;
};

QTEST_GUILESS_MAIN(TestComputer)

#include "tst_computer.moc"
