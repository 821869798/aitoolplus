; =====================================================================
; Inno Setup 脚本: AI ToolPlus 桌面客户端安装与卸载程序
; 参考规范: SimpleLive_Setup.iss
; =====================================================================

#ifndef MyAppName
#define MyAppName "AI ToolPlus"
#endif

#ifndef MyAppFullName
#define MyAppFullName "AI ToolPlus"
#endif

#ifndef MyAppVersion
#define MyAppVersion "0.3.0"
#endif

#ifndef MyAppPublisher
#define MyAppPublisher "aitoolplus contributors"
#endif

#ifndef MyAppURL
#define MyAppURL "https://github.com/821869798/aitoolplus"
#endif

#ifndef MyAppExeName
#define MyAppExeName "aitoolplus.exe"
#endif

#ifndef MyAppIcoName
#define MyAppIcoName "app.ico"
#endif

#ifndef MyOutputFilename
#define MyOutputFilename "aitoolplus-windows-x64-setup"
#endif

[Setup]
AppId={{7E61FA49-8F8D-4F70-983D-4FE7A6B296E3}
AppName={#MyAppFullName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppFullName}
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\{#MyAppIcoName}
; 允许用户在安装时选择“仅为当前用户”或“为所有用户”
PrivilegesRequiredOverridesAllowed=dialog
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\target\dist
OutputBaseFilename={#MyOutputFilename}
SetupIconFile=..\assets\aitoolplus_icon.ico
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "chinesesimp"; MessagesFile: "ChineseSimplified.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\aitoolplus_icon.ico"; DestDir: "{app}"; DestName: "{#MyAppIcoName}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppFullName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppIcoName}"
Name: "{autodesktop}\{#MyAppFullName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppIcoName}"; Tasks: desktopicon

[Registry]
; 1. 注册 Applications 系统应用信息
Root: HKA; Subkey: "Software\Classes\Applications\{#MyAppExeName}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#MyAppFullName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#MyAppExeName}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppIcoName},0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#MyAppExeName}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""; Flags: uninsdeletekey

; 2. 注册系统别名（支持 Win+R 输入 aitoolplus 直接启动）
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#MyAppExeName}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppExeName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#MyAppExeName}"; ValueType: string; ValueName: "Path"; ValueData: "{app}"; Flags: uninsdeletekey

; 3. 注册 URL Protocol: aitoolplus://
Root: HKA; Subkey: "Software\Classes\aitoolplus"; ValueType: string; ValueName: ""; ValueData: "URL:AI ToolPlus Protocol"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\aitoolplus"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\aitoolplus\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppIcoName},0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\aitoolplus\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""; Flags: uninsdeletekey

; 4. 注册 URL Protocol: aitoolbox:// (兼容旧版协议)
Root: HKA; Subkey: "Software\Classes\aitoolbox"; ValueType: string; ValueName: ""; ValueData: "URL:AI ToolPlus Protocol"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\aitoolbox"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\aitoolbox\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppIcoName},0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\aitoolbox\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""; Flags: uninsdeletekey

; 5. 注册 URL Protocol: ccswitch:// (兼容 cc-switch 深链协议)
Root: HKA; Subkey: "Software\Classes\ccswitch"; ValueType: string; ValueName: ""; ValueData: "URL:AI ToolPlus Protocol"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\ccswitch"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\ccswitch\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppIcoName},0"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\ccswitch\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""; Flags: uninsdeletekey

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppFullName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
// 在进入安装文件阶段时静默卸载旧版 NSIS 并确保退出运行中的进程
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  UninstPath: String;
  UninstDir: String;
  ResultCode: Integer;
begin
  Result := '';

  // 先结束运行中的旧版进程（例如最小化在系统托盘）
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#MyAppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(300);

  // 检测并静默卸载旧版 NSIS（不传 /DELETEDATA，完整保留 ~/.aitoolplus 配置）
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\AIToolPlus', 'UninstallString', UninstPath) or
     RegQueryStringValue(HKLM, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\AIToolPlus', 'UninstallString', UninstPath) then
  begin
    UninstPath := RemoveQuotes(UninstPath);
    if FileExists(UninstPath) then
    begin
      UninstDir := ExtractFileDir(UninstPath);
      Exec(UninstPath, '/S _?=' + UninstDir, UninstDir, SW_HIDE, ewWaitUntilTerminated, ResultCode);
      DeleteFile(UninstPath);
      RemoveDir(UninstDir);

      if RegKeyExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\AIToolPlus') or
         RegKeyExists(HKLM, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\AIToolPlus') then
      begin
        Result := '旧版本卸载未完成，请先手动卸载旧版 AI ToolPlus 后重试。';
        Exit;
      end;
    end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  // 若已启用开机自启，升级到 Inno 新目录后同步更新 Run 启动项路径
  if CurStep = ssPostInstall then
  begin
    if RegValueExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'AIToolPlus') then
    begin
      RegWriteStringValue(
        HKCU,
        'Software\Microsoft\Windows\CurrentVersion\Run',
        'AIToolPlus',
        '"' + ExpandConstant('{app}\{#MyAppExeName}') + '"'
      );
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  // 卸载时清理当前用户的开机自启项
  if CurUninstallStep = usPostUninstall then
  begin
    if RegValueExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'AIToolPlus') then
      RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'AIToolPlus');
  end;
end;
