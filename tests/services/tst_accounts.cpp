// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusMetaType>
#include <QDBusObjectPath>
#include <QDBusVirtualObject>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QSignalSpy>
#include <QTemporaryFile>
#include <QTest>

#include <crypt.h>
#include <unistd.h>

#include <memory>

using namespace Qt::StringLiterals;

// An entry of the LoginHistory property
struct Login
{
    qint64 loginTime = 0;
    qint64 logoutTime = 0;
    QVariantMap details;
};

QDBusArgument &operator<<(QDBusArgument &argument, const Login &login)
{
    argument.beginStructure();
    argument << login.loginTime << login.logoutTime << login.details;
    argument.endStructure();
    return argument;
}

const QDBusArgument &operator>>(const QDBusArgument &argument, Login &login)
{
    argument.beginStructure();
    argument >> login.loginTime >> login.logoutTime >> login.details;
    argument.endStructure();
    return argument;
}

// Just enough of AccountsService for the tests
class FakeAccounts : public QDBusVirtualObject
{
public:
    explicit FakeAccounts(const QDBusConnection &bus)
        : m_bus(bus)
    {
        addUser(getuid(), u"alice"_s, u"Alice"_s);
        addUser(getuid() + 1, u"bob"_s, QString());
    }

    static QString path(qint64 uid)
    {
        return u"/org/freedesktop/Accounts/User%1"_s.arg(uid);
    }

    void addUser(qint64 uid, const QString &userName, const QString &realName)
    {
        users[path(uid)] = {{u"Uid"_s, static_cast<quint64>(uid)},
                            {u"UserName"_s, userName},
                            {u"RealName"_s, realName},
                            {u"AccountType"_s, 0},
                            {u"LoginHistory"_s,
                             QVariant::fromValue(QList<Login>{
                                 {1000, 2000, {{u"type"_s, u"tty2"_s}}},
                                 {3000, 0, {{u"type"_s, u":0"_s}}}})},
                            {u"Languages"_s, QStringList{u"it_IT.UTF-8"_s}}};
    }

    void emitSignal(const QString &objectPath, const QString &interface, const QString &name,
                    const QVariantList &arguments = {})
    {
        auto signal = QDBusMessage::createSignal(objectPath, interface, name);
        signal.setArguments(arguments);
        m_bus.send(signal);
    }

    QString introspect(const QString &) const override
    {
        return QString();
    }

    bool handleMessage(const QDBusMessage &message, const QDBusConnection &connection) override
    {
        const QString member = message.member();
        const QVariantList arguments = message.arguments();
        const QString userInterface = u"org.freedesktop.Accounts.User"_s;
        QVariantList result;

        if (member == "GetAll"_L1) {
            if (message.path() == "/org/freedesktop/Accounts"_L1)
                result << QVariantMap{{u"DaemonVersion"_s, u"test"_s},
                                      {u"HasMultipleUsers"_s, true}};
            else
                result << users.value(message.path());
        } else if (member == "ListCachedUsers"_L1) {
            QList<QDBusObjectPath> paths;
            for (auto it = users.cbegin(); it != users.cend(); ++it)
                paths << QDBusObjectPath(it.key());
            result << QVariant::fromValue(paths);
        } else if (member == "FindUserById"_L1) {
            result << QVariant::fromValue(QDBusObjectPath(path(arguments.at(0).toLongLong())));
        } else if (member == "SetRealName"_L1) {
            users[message.path()][u"RealName"_s] = arguments.at(0);
            emitSignal(message.path(), userInterface, u"Changed"_s);
        } else if (member == "SetIconFile"_L1) {
            users[message.path()][u"IconFile"_s] = arguments.at(0);
            emitSignal(message.path(), userInterface, u"Changed"_s);
        } else if (member == "GetUsersLanguages"_L1) {
            result << QStringList{u"it_IT.UTF-8"_s, u"en_US.UTF-8"_s};
        } else if (member == "GetPasswordExpirationPolicy"_L1) {
            for (qint64 value : {86400, -1, 1, 90, 7, -1})
                result << value;
        } else if (member == "SetPasswordExpirationPolicy"_L1
                   || member == "SetUserExpirationPolicy"_L1) {
            policy = arguments;
        } else if (member == "SetPassword"_L1) {
            password = arguments.at(0).toString();
        } else {
            connection.send(message.createErrorReply(
                u"org.freedesktop.Accounts.Error.PermissionDenied"_s, u"Not allowed"_s));
            return true;
        }

        connection.send(message.createReply(result));
        return true;
    }

    QMap<QString, QVariantMap> users;
    QString password;
    QVariantList policy;

private:
    QDBusConnection m_bus;
};

class TestAccounts : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase()
    {
        auto bus = QDBusConnection::connectToBus(qEnvironmentVariable("DBUS_SYSTEM_BUS_ADDRESS"),
                                                 u"fake"_s);
        QVERIFY(bus.isConnected());
        qDBusRegisterMetaType<Login>();
        qDBusRegisterMetaType<QList<Login>>();
        m_fake = std::make_unique<FakeAccounts>(bus);
        QVERIFY(bus.registerVirtualObject(u"/org/freedesktop/Accounts"_s, m_fake.get(),
                                          QDBusConnection::SubPath));
        QVERIFY2(bus.registerService(u"org.freedesktop.Accounts"_s), "Run this test with ctest");

        m_engine.addImportPath(QStringLiteral(FLUO_QML_DIR));
        QQmlComponent component(&m_engine);
        component.setData(R"(
            import QtQml
            import Fluo.Services.AccountsService

            QtObject {
                readonly property var accounts: Accounts
                readonly property var user: Accounts.currentUser
                readonly property string name: user?.displayName ?? ""
                readonly property int count: Accounts.users.count

                function rename(name) { user.setRealName(name); }
                function setIcon(path) { user.setIconFile(path); }
                function setPassword(password) { user.setPassword(password); }
                function setShell(shell) { user.setShell(shell); }
                function history() {
                    return user.loginHistory.map(entry => [
                            entry.loginTime.getTime(), entry.logoutTime.getTime() || 0, entry.type
                        ].join(" "));
                }
                function loadPolicy() { user.loadExpirationPolicy(); }
                function policy() {
                    const p = user.expirationPolicy;
                    return [p.valid, p.accountExpiration.getTime(), p.minDaysBetweenChanges,
                        p.maxDaysBetweenChanges, p.daysToWarn,
                        p.daysAfterExpirationUntilLock].join(" ");
                }
                function setPasswordPolicy() { user.setPasswordExpirationPolicy(1, 90, 7, -1); }
                function expire(seconds) { user.setAccountExpiration(new Date(seconds * 1000)); }
                function neverExpire() { user.setAccountExpiration(new Date(NaN)); }
                function loadLanguages() { Accounts.loadUsersLanguages(); }
                function displayName(row) { return Accounts.users.get(row).displayName; }
            }
        )",
                          QUrl());
        m_root.reset(component.create());
        QVERIFY2(m_root, qPrintable(component.errorString()));
    }

    void loadsAccounts()
    {
        auto *accounts = m_root->property("accounts").value<QObject *>();
        QTRY_VERIFY(accounts->property("available").toBool());
        QCOMPARE(accounts->property("daemonVersion").toString(), u"test"_s);
        QVERIFY(accounts->property("hasMultipleUsers").toBool());
        QTRY_COMPARE(m_root->property("count").toInt(), 2);
        QTRY_COMPARE(m_root->property("name").toString(), u"Alice"_s);

        // The user name stands in for a missing real name
        QStringList names;
        for (int row = 0; row < 2; ++row) {
            QVariant name;
            QVERIFY(QMetaObject::invokeMethod(m_root.get(), "displayName", Q_RETURN_ARG(QVariant, name),
                                              Q_ARG(QVariant, row)));
            names << name.toString();
        }
        names.sort();
        QCOMPARE(names, QStringList({u"Alice"_s, u"bob"_s}));
    }

    void followsChanges()
    {
        invoke("rename", u"Alice Liddell"_s);
        QTRY_COMPARE(m_root->property("name").toString(), u"Alice Liddell"_s);
    }

    void exposesOnlyExistingIcons()
    {
        auto *user = m_root->property("user").value<QObject *>();
        QTemporaryFile file;
        QVERIFY(file.open());

        invoke("setIcon", file.fileName());
        QTRY_COMPARE(user->property("iconSource").toUrl().toLocalFile(), file.fileName());

        invoke("setIcon", u"/nonexistent"_s);
        QTRY_VERIFY(user->property("iconSource").toUrl().isEmpty());
    }

    void sendsHashedPasswords()
    {
        invoke("setPassword", u"secret"_s);
        QTRY_VERIFY(!m_fake->password.isEmpty());

        crypt_data data = {};
        const QByteArray hash = m_fake->password.toLatin1();
        QVERIFY(hash != "secret");
        QCOMPARE(QByteArray(crypt_r("secret", hash.constData(), &data)), hash);
    }

    void exposesLoginHistory()
    {
        QCOMPARE(call("history").toStringList(),
                 QStringList({u"1000000 2000000 tty2"_s, u"3000000 0 :0"_s}));
    }

    void readsUsersLanguages()
    {
        auto *accounts = m_root->property("accounts").value<QObject *>();
        call("loadLanguages");
        QTRY_COMPARE(accounts->property("usersLanguages").toStringList(),
                     QStringList({u"it_IT.UTF-8"_s, u"en_US.UTF-8"_s}));
    }

    void readsExpirationPolicy()
    {
        QVERIFY(call("policy").toString().startsWith("false "_L1));
        call("loadPolicy");
        QTRY_COMPARE(call("policy").toString(), u"true 86400000 1 90 7 -1"_s);
    }

    void writesExpirationPolicy()
    {
        call("setPasswordPolicy");
        QTRY_COMPARE(m_fake->policy, QVariantList({1LL, 90LL, 7LL, -1LL}));

        QVERIFY(QMetaObject::invokeMethod(m_root.get(), "expire", Q_ARG(QVariant, 86400)));
        QTRY_COMPARE(m_fake->policy, QVariantList({86400LL}));

        call("neverExpire");
        QTRY_COMPARE(m_fake->policy, QVariantList({-1LL}));
    }

    void reportsErrors()
    {
        auto *user = m_root->property("user").value<QObject *>();
        QSignalSpy spy(user, SIGNAL(requestFailed(QString,QString,QString)));

        invoke("setShell", u"/bin/false"_s);
        QTRY_COMPARE(spy.count(), 1);
        QCOMPARE(spy.at(0).at(0).toString(), u"SetShell"_s);
        QCOMPARE(spy.at(0).at(1).toString(), u"org.freedesktop.Accounts.Error.PermissionDenied"_s);
    }

    void followsAddedAndDeletedUsers()
    {
        const QString manager = u"/org/freedesktop/Accounts"_s;
        const QString interface = u"org.freedesktop.Accounts"_s;
        const qint64 uid = getuid() + 2;
        const auto path = QVariant::fromValue(QDBusObjectPath(FakeAccounts::path(uid)));

        m_fake->addUser(uid, u"carol"_s, u"Carol"_s);
        m_fake->emitSignal(manager, interface, u"UserAdded"_s, {path});
        QTRY_COMPARE(m_root->property("count").toInt(), 3);

        m_fake->users.remove(FakeAccounts::path(uid));
        m_fake->emitSignal(manager, interface, u"UserDeleted"_s, {path});
        QTRY_COMPARE(m_root->property("count").toInt(), 2);
    }

private:
    QVariant call(const char *function)
    {
        QVariant result;
        if (!QMetaObject::invokeMethod(m_root.get(), function, Q_RETURN_ARG(QVariant, result)))
            qWarning("Cannot call %s", function);
        return result;
    }

    void invoke(const char *function, const QString &argument)
    {
        QVERIFY(QMetaObject::invokeMethod(m_root.get(), function, Q_ARG(QVariant, argument)));
    }

    std::unique_ptr<FakeAccounts> m_fake;
    QQmlEngine m_engine;
    std::unique_ptr<QObject> m_root;
};

QTEST_GUILESS_MAIN(TestAccounts)

#include "tst_accounts.moc"
