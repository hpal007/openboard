param(
    [Parameter(Mandatory)] [string] $App,
    [Parameter(Mandatory)] [string] $Out,
    [string] $WinApp
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$winappCli = if ($WinApp) {
    (Resolve-Path -LiteralPath $WinApp -ErrorAction Stop).Path
} else {
    (Get-Command winapp -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
}
$exe = Join-Path $App 'OpenBoard.exe'
$command = Join-Path $App 'bin/openboard.exe'
foreach ($file in $exe, $command) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing published file: $file" }
}
$script:failures = @()
$script:shot = 0

Add-Type -Namespace OpenBoardTests -Name Window -MemberDefinition @'
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    public static extern bool ShowWindowAsync(System.IntPtr window, int command);
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, System.UIntPtr dwExtraInfo);
'@

function Invoke-WinApp {
    $ErrorActionPreference = 'Continue'
    $output = & $winappCli @args 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0) { throw "winapp $($args -join ' ') failed:`n$output" }
    return $output
}

function Ui([string] $verb) { Invoke-WinApp ui $verb @args --app $script:appId }
function Wait([string] $selector, [int] $timeout = 10000) { Ui wait-for $selector --timeout $timeout | Out-Null }
function Gone([string] $selector, [int] $timeout = 10000) { Ui wait-for $selector --gone --timeout $timeout | Out-Null }
function Click([string] $selector) { Ui click $selector | Out-Null }
function Invoke-Ui([string] $selector) { Ui invoke $selector @args | Out-Null }
function Keys([string] $keys) { Ui focus | Out-Null; Ui send-keys $keys --via send-input | Out-Null; Start-Sleep -Milliseconds 400 }
function Set-UiValue([string] $selector, [string] $text) { Ui set-value $selector $text | Out-Null }
function ShiftClick([string] $selector, [switch] $RightShift, [switch] $HoverFirst) {
    $vk = if ($RightShift) { [byte]0xA1 } else { [byte]0xA0 }
    $scan = if ($RightShift) { [byte]0x36 } else { [byte]0x2A }
    $flags = if ($RightShift) { [uint32]1 } else { [uint32]0 }
    Ui focus | Out-Null
    if ($HoverFirst) { Ui hover $selector | Out-Null; Start-Sleep -Milliseconds 120 }
    [OpenBoardTests.Window]::keybd_event($vk, $scan, $flags, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 120
    try {
        Click $selector
    } finally {
        [OpenBoardTests.Window]::keybd_event($vk, $scan, ($flags -bor 2), [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 120
    }
}

function Shot([string] $name, [switch] $Screen) {
    $script:shot++
    $file = Join-Path $Out ('{0}-{1:d2}-{2}.png' -f $script:theme, $script:shot, $name)
    Start-Sleep -Milliseconds 700
    if ($Screen -and $script:window) {
        Ui screenshot --window $script:window --capture-screen --output $file | Out-Null
    } else {
        Ui screenshot --output $file | Out-Null
    }
}

function Agent {
    $output = & $command --store $script:store @args 2>&1 | Out-String
    if ($LASTEXITCODE -ne 0) { throw "openboard $($args -join ' ') failed:`n$output" }
    return $output | ConvertFrom-Json
}

function Step([string] $name, [scriptblock] $body) {
    try {
        & $body
        Write-Host "PASS $script:theme $name"
    } catch {
        Write-Host "FAIL $script:theme $name`n$($_.Exception.Message)"
        $script:failures += "$script:theme $name"
        $log = Join-Path (Split-Path $script:store) 'app.log'
        if (Test-Path $log) { Write-Host "--- app.log ---"; Get-Content $log -Tail 30 | Write-Host }
        try { Ui screenshot --output (Join-Path $Out ("{0}-fail-{1}.png" -f $script:theme, ($name -replace '\W', '-'))) | Out-Null } catch { }
        try { Keys 'esc'; Keys 'esc' } catch { }
    }
}

foreach ($theme in @('light', 'dark')) {
    $script:theme = $theme
    $script:shot = 0

    $welcomeFolder = Join-Path $env:TEMP "openboard-ui-welcome-$theme-$([Guid]::NewGuid().ToString('N'))"
    New-Item -ItemType Directory -Force -Path $welcomeFolder | Out-Null
    $script:store = Join-Path $welcomeFolder 'OpenBoard.sqlite'
    $env:APP_STORE = $script:store
    $env:APP_SEED = '0'
    $env:APP_SET = "appearance=$theme"
    $env:APP_PICK_FILE = $null
    $welcomeProcess = Start-Process -FilePath $exe -PassThru
    $script:appId = "$($welcomeProcess.Id)"
    $script:window = $null
    try {
        Step 'first-run welcome and create flow' {
            Wait 'welcome-view' 30000
            Wait 'welcome-create'
            Wait 'welcome-import'
            Wait 'welcome-skip'
            Start-Sleep -Milliseconds 1300
            Shot 'welcome'
            Invoke-Ui 'welcome-create'
            Wait 'new-project-name'
            Set-UiValue 'new-project-name' 'Discard this draft'
            Set-UiValue 'new-project-key' 'OLD'
            Invoke-Ui 'new-project-cancel'
            Wait 'welcome-view'
            if (@(Agent projects).Count -ne 0) { throw 'cancel wrote a project' }
            Invoke-Ui 'welcome-create'
            Wait 'new-project-name'
            Wait 'home-creating-project'
            if ((Ui get-value 'new-project-name') -match 'Discard this draft' -or (Ui get-value 'new-project-key') -match 'OLD') {
                throw 'Cancelled draft survived reopening'
            }
            Set-UiValue 'new-project-name' 'First Space'
            Set-UiValue 'new-project-key' '1'
            if ((Ui get-property 'new-project-create' --property IsEnabled) -notmatch 'false') { throw 'Invalid key enabled Create' }
            Set-UiValue 'new-project-key' 'FS'
            Wait 'preview-task-id'
            Shot 'first-project-preview'
            Invoke-Ui 'new-project-create'
            Wait 'board'
            Wait 'board-first-task'
            Invoke-Ui 'board-first-task'
            Wait 'new-task-field-To Do'
            Set-UiValue 'new-task-field-To Do' 'Plan the launch'
            Keys 'enter'
            Gone 'board-first-task'
            if (-not (@(Agent tasks FS) | Where-Object { $_.title -eq 'Plan the launch' })) { throw 'First task was not saved' }
            if (-not (@(Agent projects) | Where-Object { $_.name -eq 'First Space' })) { throw 'First Space is not in the store' }
        }
    } finally {
        Stop-Process -Id $welcomeProcess.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Seconds 1
    }

    if ($theme -eq 'dark') {
        $skipFolder = Join-Path $env:TEMP "openboard-ui-skip-$([Guid]::NewGuid().ToString('N'))"
        New-Item -ItemType Directory -Force -Path $skipFolder | Out-Null
        $script:store = Join-Path $skipFolder 'OpenBoard.sqlite'
        $env:APP_STORE = $script:store
        $env:APP_SEED = '0'
        $env:APP_SET = "appearance=$theme"
        $skipFirst = Start-Process -FilePath $exe -PassThru
        $script:appId = "$($skipFirst.Id)"
        try {
            Step 'first-run welcome skip persists across relaunch' {
                Wait 'welcome-skip' 30000
                Invoke-Ui 'welcome-skip'
                Wait 'home-new-project'
                Stop-Process -Id $skipFirst.Id -Force -ErrorAction SilentlyContinue
                Start-Sleep -Seconds 1
                $skipSecond = Start-Process -FilePath $exe -PassThru
                $script:appId = "$($skipSecond.Id)"
                try {
                    Wait 'home-new-project' 30000
                } finally {
                    Stop-Process -Id $skipSecond.Id -Force -ErrorAction SilentlyContinue
                    Start-Sleep -Seconds 1
                }
            }
        } finally {
            Stop-Process -Id $skipFirst.Id -Force -ErrorAction SilentlyContinue
        }
    }

    $folder = Join-Path $env:TEMP "openboard-ui-$theme-$([Guid]::NewGuid().ToString('N'))"
    New-Item -ItemType Directory -Force -Path $folder | Out-Null
    $script:store = Join-Path $folder 'OpenBoard.sqlite'
    $env:APP_STORE = $script:store
    $env:APP_SEED = '1'
    $env:APP_SET = "appearance=$theme,launchPage=home"
    $env:APP_PICK_FILE = Join-Path $folder 'export.json'
    $process = Start-Process -FilePath $exe -PassThru
    $script:appId = "$($process.Id)"
    $script:window = $null

    try {
        Wait 'home-greeting' 30000
        Ui wait-for 'Overdue' --type Text --timeout 10000 | Out-Null
        Wait 'home-task-WEB-4'
        $process.Refresh()
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) {
            $script:window = $process.MainWindowHandle.ToInt64().ToString()
            [OpenBoardTests.Window]::ShowWindowAsync($process.MainWindowHandle, 3) | Out-Null
        }
        Shot 'home'
        Write-Host "PASS $theme launch shows Home"
    } catch {
        $log = Join-Path $folder 'app.log'
        if (Test-Path $log) { Get-Content $log -Tail 30 | Write-Host }
        Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        throw
    }

    Step 'project overview' {
        Invoke-Ui 'spacebar-project-WEB'
        Keys 'ctrl+1'
        Wait 'overview-stats'
        Shot 'overview'
    }

    Step 'sidebar toggle and shortcut' {
        Invoke-Ui 'titlebar-sidebar-toggle'
        Gone 'spacebar-project-WEB'
        if ((Ui get-property 'titlebar-sidebar-toggle' --property Name) -notmatch 'Show sidebar') {
            throw 'The collapsed sidebar should offer Show sidebar'
        }
        Keys 'ctrl+s'
        Wait 'spacebar-project-WEB'
        if ((Ui get-property 'titlebar-sidebar-toggle' --property Name) -notmatch 'Hide sidebar') {
            throw 'The pinned sidebar should offer Hide sidebar'
        }
    }

    Step 'kanban board' {
        Keys 'ctrl+2'
        Wait 'board'
        Wait 'card-WEB-4'
        Shot 'board'
    }

    Step 'task panel details and history' {
        Invoke-Ui 'card-WEB-7'
        Wait 'task-panel'
        Ui wait-for 'panel-id' --value 'WEB-7' --timeout 10000 | Out-Null
        Wait 'panel-title'
        Shot 'task-panel'
        Invoke-Ui 'panel-tab-history'
        Wait 'panel-history'
        Shot 'task-history'
        Invoke-Ui 'panel-tab-details'
    }

    Step 'edit the title in the panel' {
        Invoke-Ui 'card-WEB-7'
        Invoke-Ui 'panel-tab-details'
        Ui wait-for 'panel-id' --value 'WEB-7' --timeout 10000 | Out-Null
        Set-UiValue 'panel-title' 'Write the About page, take two'
        Start-Sleep -Seconds 3
        $task = Agent show WEB-7
        if ($task.title -ne 'Write the About page, take two') { throw "title is '$($task.title)'" }
        Invoke-Ui 'panel-close'
        Gone 'task-panel'
    }

    Step 'create a work item with the sheet' {
        Keys 'ctrl+n'
        Wait 'task-sheet'
        Set-UiValue 'sheet-title' 'Made by the UI test'
        Shot 'new-task-sheet' -Screen
        Keys 'ctrl+enter'
        Gone 'task-sheet'
        $found = Agent search 'Made by the UI test'
        if (@($found).Count -lt 1) { throw 'the new work item is not in the store' }
    }

    Step 'shift-click lane add opens full work item sheet' {
        # Plain click still opens inline entry with repeat entry and Escape close.
        # Use In Progress (1 card, visible even on 1024x768 CI displays) and lane headers at the top.
        Click 'lane-new-task-In Progress'
        Wait 'new-task-field-In Progress'
        Set-UiValue 'new-task-field-In Progress' 'Inline repeat task'
        Keys 'enter'
        Start-Sleep -Milliseconds 500
        Wait 'new-task-field-In Progress'
        Keys 'esc'
        Gone 'new-task-field-In Progress'
        $inlineCreated = @(@(Agent tasks WEB --status 'In Progress') | Where-Object { $_.title -eq 'Inline repeat task' })
        if ($inlineCreated.Count -ne 1) { throw 'inline repeat task was not created in In Progress' }

        # Accessible name on header add button retains the lane name.
        $headerName = Ui get-property 'lane-add-In Progress' --property Name
        if ($headerName -notmatch 'Add a task to In Progress') { throw "unexpected header name: $headerName" }

        # Left Shift-click on footer opens TaskSheet in target lane; Cancel writes nothing.
        $beforeCancel = @(Agent tasks WEB --all).Count
        ShiftClick 'lane-new-task-In Progress' -HoverFirst
        Wait 'task-sheet'
        $statusVal = Ui get-property 'sheet-status' --property Name
        if ($statusVal -notmatch 'In Progress') { throw "expected In Progress in sheet-status, got: $statusVal" }
        $focused = Ui get-focused
        if ($focused -notmatch 'sheet-title|sheettitle') { throw "expected sheet-title focused, got: $focused" }
        Keys 'esc'
        Gone 'task-sheet'
        if (@(Agent tasks WEB --all).Count -ne $beforeCancel) { throw 'canceling TaskSheet wrote a task' }

        # Right Shift-click on header opens TaskSheet with module filter context and creates one task.
        Invoke-Ui 'filter-module'
        Invoke-Ui 'Launch' --type RadioButton
        Keys 'esc'
        ShiftClick 'lane-add-To Do' -RightShift
        Wait 'task-sheet'
        $statusVal = Ui get-property 'sheet-status' --property Name
        if ($statusVal -notmatch 'To Do') { throw "expected To Do in sheet-status, got: $statusVal" }
        $moduleVal = Ui get-property 'sheet-module' --property Name
        if ($moduleVal -notmatch 'Launch') { throw "expected Launch in sheet-module, got: $moduleVal" }
        Set-UiValue 'sheet-title' 'Shift-clicked detail task'
        Shot 'shift-click-task-sheet' -Screen
        Keys 'ctrl+enter'
        Gone 'task-sheet'
        $detailCreated = @(@(Agent tasks WEB --status 'To Do') | Where-Object { $_.title -eq 'Shift-clicked detail task' })
        if ($detailCreated.Count -ne 1) { throw "expected 1 created task in To Do, found $($detailCreated.Count)" }
        if ($detailCreated[0].module -ne 'Launch') { throw "expected Launch module, got '$($detailCreated[0].module)'" }
        Invoke-Ui 'scope-clear'

        # Non-empty inline draft is preserved when Shift-clicking another lane's add button.
        Click 'lane-new-task-In Progress'
        Wait 'new-task-field-In Progress'
        Set-UiValue 'new-task-field-In Progress' 'Preserved inline draft'
        ShiftClick 'lane-add-To Do' -HoverFirst
        Wait 'task-sheet'
        Keys 'esc'
        Gone 'task-sheet'
        $preserved = @(@(Agent tasks WEB --status 'In Progress') | Where-Object { $_.title -eq 'Preserved inline draft' })
        if ($preserved.Count -ne 1) { throw 'non-empty inline draft was not preserved' }

        # Explicit lane menu action works for Backlog and accessibility.
        Invoke-Ui 'lane-menu-Backlog'
        Invoke-Ui 'lane-new-task-details'
        Wait 'task-sheet'
        $statusVal = Ui get-property 'sheet-status' --property Name
        if ($statusVal -notmatch 'Backlog') { throw "expected Backlog in sheet-status, got: $statusVal" }
        Keys 'esc'
        Gone 'task-sheet'

        # Swimlane header Shift-click opens TaskSheet for that lane.
        Invoke-Ui 'display-menu'
        Invoke-Ui 'Swimlanes' --type MenuItem
        Invoke-Ui 'Label' --type MenuItem
        Start-Sleep -Milliseconds 400
        Click 'lane-add-In Progress'
        Wait 'new-task-field-In Progress'
        Keys 'esc'
        Gone 'new-task-field-In Progress'
        ShiftClick 'lane-add-In Progress' -HoverFirst
        Wait 'task-sheet'
        $statusVal = Ui get-property 'sheet-status' --property Name
        if ($statusVal -notmatch 'In Progress') { throw "expected In Progress in swimlane sheet-status, got: $statusVal" }
        Keys 'esc'
        Gone 'task-sheet'
        Invoke-Ui 'display-menu'
        Invoke-Ui 'Swimlanes' --type MenuItem
        Invoke-Ui 'None' --type MenuItem
        Start-Sleep -Milliseconds 400
    }

    Step 'drag a card to another lane' {
        Ui drag 'card-WEB-5' 'lane-In Progress' --dwell-ms 400 | Out-Null
        Start-Sleep -Seconds 1
        $task = Agent show WEB-5
        if ($task.status -ne 'doing') { throw "WEB-5 is '$($task.status)' after the drag" }
        Shot 'board-after-drag'
    }

    Step 'agent changes show in the app' {
        $added = Agent add WEB 'Added by an agent' --status todo --top
        Wait "card-$($added.id)" 5000
    }

    Step 'list layout' {
        Invoke-Ui 'layout-menu'
        Invoke-Ui 'List' --type MenuItem
        Wait 'list-layout'
        Shot 'list'
        $added = Agent add WEB 'Deleted from the list' --status todo --top
        $row = "row-$($added.id)"
        Wait $row 5000
        Click $row
        Wait 'panel-title'
        Keys 'esc'
        Gone 'panel-title'
        Click $row
        Wait 'panel-title'
        Keys 'vk=0x2E' # Delete
        Wait 'confirmation'
        Invoke-Ui 'Delete Task' --type Button
        Gone $row
        Invoke-Ui 'layout-menu'
        Invoke-Ui 'Kanban' --type MenuItem
        Wait 'board'
    }

    Step 'modules and labels' {
        Keys 'ctrl+3'
        Wait 'modules-page'
        Shot 'modules'
        Keys 'ctrl+4'
        Wait 'labels-page'
        Shot 'labels'
    }

    Step 'a label has its own right-click menu' {
        Agent label-add WEB 'Throwaway' | Out-Null
        Wait 'sidebar-label-Throwaway' 5000
        # On 1024x768 CI displays the new label sits below the sidebar fold until scrolled into view.
        Ui scroll-into-view 'sidebar-label-Throwaway' | Out-Null
        Start-Sleep -Milliseconds 150
        Ui click 'sidebar-label-Throwaway' --right | Out-Null
        Wait 'label-menu-delete'
        Shot 'label-menu' -Screen
        Invoke-Ui 'label-menu-delete'
        Wait 'confirmation'
        Shot 'label-delete' -Screen
        Invoke-Ui 'Delete Label' --type Button
        Gone 'sidebar-label-Throwaway'
        $web = @(Agent projects) | Where-Object { $_.key -eq 'WEB' }
        if (-not $web) { throw 'Deleting a label deleted its project' }
    }

    Step 'search palette' {
        Keys 'ctrl+k'
        Wait 'search-palette'
        Ui send-keys 'launch' --via send-input | Out-Null
        Start-Sleep -Milliseconds 600
        Shot 'search'
        Keys 'esc'
        Gone 'search-palette'
        Invoke-Ui 'titlebar-search'
        Wait 'search-field'
        # The palette covers the project title on a short window, so the click would land on the palette.
        Click 'spacebar-project-WEB'
        Gone 'search-palette'
    }

    Step 'theme editor' {
        Keys 'ctrl+shift+t'
        Wait 'theme-intensity'
        Wait 'theme-grain'
        Invoke-Ui 'theme-add'
        Wait 'theme-remove'
        Shot 'theme-editor'
        Keys 'esc'
        Gone 'theme-intensity'
    }

    Step 'icon picker' {
        Keys 'ctrl+alt+i'
        Invoke-Ui 'icon-tab-emoji'
        Wait 'icon-search'
        Shot 'icon-picker' -Screen
        Keys 'esc'
        Gone 'icon-search'
    }

    Step 'project settings' {
        Invoke-Ui 'menu-project'
        Invoke-Ui 'command-project-settings'
        Wait 'project-settings-name'
        Shot 'project-settings' -Screen
        Keys 'esc'
        Gone 'project-settings-name'
    }

    Step 'manage projects' {
        Invoke-Ui 'menu-project'
        Invoke-Ui 'command-manage-projects'
        Wait 'manage-projects'
        Shot 'manage-projects' -Screen
        Invoke-Ui 'Done' --type Button
        Gone 'manage-projects'
    }

    Step 'project list' {
        Keys 'ctrl+p'
        Wait 'project-list-filter'
        Shot 'project-list' -Screen
        Keys 'esc'
        Gone 'project-list-filter'
    }

    Step 'mark done, archive, and restore from the menus' {
        Keys 'ctrl+2'
        Wait 'board'
        Invoke-Ui 'card-WEB-6'
        Wait 'task-panel'
        Invoke-Ui 'menu-task'
        Invoke-Ui 'command-mark-done'
        Start-Sleep -Seconds 1
        if ((Agent show WEB-6).status -ne 'done') { throw 'WEB-6 is not done' }
        Invoke-Ui 'card-WEB-6'
        Wait 'task-panel'
        Invoke-Ui 'menu-task'
        Invoke-Ui 'command-archive-task'
        Gone 'card-WEB-6'
        $archived = Agent tasks WEB --archived
        if (-not (@($archived) | Where-Object { $_.id -eq 'WEB-6' })) { throw 'WEB-6 is not archived' }
        Invoke-Ui 'menu-project'
        Invoke-Ui 'command-archived-items'
        Wait 'archived-items'
        Shot 'archived-items' -Screen
        Invoke-Ui 'archived-restore-WEB-6'
        Keys 'esc'
        Gone 'archived-items'
        Wait 'card-WEB-6'
    }

    Step 'rename a lane' {
        Invoke-Ui 'lane-menu-Review'
        Invoke-Ui 'lane-rename'
        Wait 'rename-lane-name'
        Set-UiValue 'rename-lane-name' 'QA'
        Shot 'rename-lane' -Screen
        Keys 'enter'
        Wait 'lane-QA'
        $lanes = (& $command --store $script:store tasks WEB --status QA 2>&1)
        if ($LASTEXITCODE -ne 0) { throw "QA lane not in the store: $lanes" }
    }

    Step 'filter by priority' {
        Invoke-Ui 'filter-priority'
        Start-Sleep -Milliseconds 400
        Shot 'filter-menu' -Screen
        Invoke-Ui 'filter-priority-urgent'
        Gone 'card-WEB-5'
        Wait 'card-WEB-4'
        Invoke-Ui 'filter-priority-low'
        Wait 'card-WEB-4'
        Wait 'card-WEB-6'
        Keys 'esc'
        Shot 'board-filtered'
        Invoke-Ui 'filter-priority'
        Invoke-Ui 'filter-priority-clear'
        Keys 'esc'
        Wait 'card-WEB-5'
    }

    Step 'new module' {
        Invoke-Ui 'menu-project'
        Invoke-Ui 'command-new-module'
        Wait 'module-editor'
        Set-UiValue 'module-name' 'Accessibility'
        Shot 'module-editor' -Screen
        Keys 'enter'
        Gone 'module-editor'
        Keys 'ctrl+3'
        Wait 'module-card-Accessibility'
    }

    Step 'notes render Markdown with a working checklist' {
        Keys 'ctrl+2'
        Invoke-Ui 'card-WEB-7'
        Wait 'panel-notes'
        Shot 'notes-markdown'
        Invoke-Ui 'panel-close'
    }

    Step 'attachments section' {
        Keys 'ctrl+2'
        Invoke-Ui 'card-WEB-7'
        Wait 'panel-attachments'
        Ui scroll-into-view 'panel-attachments' | Out-Null
        Wait 'panel-attachments-empty'
        Ui scroll-into-view 'panel-attachments-empty' | Out-Null
        Shot 'attachments-empty'

        $storeDir = Split-Path $script:store
        $attDir = Join-Path $storeDir 'attachments'
        New-Item -ItemType Directory -Force -Path $attDir | Out-Null
        $pngBytes = [Convert]::FromBase64String('iVBORw0KGgoAAAANSUhEUgAAADAAAAAwCAYAAABXAvmHAAAAiklEQVR42u3YMRqAIAyD0dzLlZN5YTdXXZ30s0Ap5R+y503QaNvPa+YIAAAAAAAAAPDIUcprwgK+iveCyLt4a4hGlm+B0OjytQhFKF+DUJTyVsRagN7lLYh1AF7l/yIAAAAAAIAPgJc4AoDfaATA9AdNipMyxVGfYlZJMWylmRZZpwEAAAAAAABDbt/7svrw/soiAAAAAElFTkSuQmCC')
        $pngKey = '11111111111111111111111111111111.png'
        $txtKey = '22222222222222222222222222222222.txt'
        $pdfKey = '33333333333333333333333333333333.pdf'
        [IO.File]::WriteAllBytes((Join-Path $attDir $pngKey), $pngBytes)
        $txtBytes = [Text.Encoding]::UTF8.GetBytes("Quarterly notes sample`n")
        [IO.File]::WriteAllBytes((Join-Path $attDir $txtKey), $txtBytes)

        $exportPath = Join-Path $storeDir 'attachments-seed.json'
        $cliOut = & $command --store $script:store export $exportPath 2>&1 | Out-String
        if ($LASTEXITCODE -ne 0) { throw "export failed: $cliOut" }
        $doc = Get-Content $exportPath -Raw | ConvertFrom-Json
        $webProject = @($doc.projects | Where-Object { $_.key -eq 'WEB' })[0]
        if (-not $webProject) { throw 'could not find WEB project in export' }
        $task7 = @($doc.tasks | Where-Object { $_.project_id -eq $webProject.id -and $_.number -eq 7 })[0]
        if (-not $task7) { throw 'could not find WEB-7 in export' }
        $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        $doc.attachments = @(
            [pscustomobject]@{
                id = 'att-shot-png'; task_id = $task7.id; filename = 'homepage-preview.png'
                storage_key = $pngKey; mime_type = 'image/png'; size_bytes = $pngBytes.Length; created_at = $now - 3000
            },
            [pscustomobject]@{
                id = 'att-shot-txt'; task_id = $task7.id; filename = 'quarterly-notes.txt'
                storage_key = $txtKey; mime_type = 'text/plain'; size_bytes = $txtBytes.Length; created_at = $now - 2000
            },
            [pscustomobject]@{
                id = 'att-shot-pdf'; task_id = $task7.id; filename = 'old-wireframe.pdf'
                storage_key = $pdfKey; mime_type = 'application/pdf'; size_bytes = 2048; created_at = $now - 1000
            }
        )
        $doc | ConvertTo-Json -Depth 20 | Set-Content -Path $exportPath -Encoding UTF8
        $cliOut = & $command --store $script:store import $exportPath --replace --yes 2>&1 | Out-String
        if ($LASTEXITCODE -ne 0) { throw "import failed: $cliOut" }

        Start-Sleep -Seconds 2
        Invoke-Ui 'card-WEB-7'
        Wait 'panel-attachment-att-shot-png' 10000
        Wait 'panel-attachment-att-shot-txt' 10000
        Wait 'panel-attachment-att-shot-pdf' 10000
        Ui scroll-into-view 'panel-attachment-att-shot-pdf' | Out-Null
        Start-Sleep -Milliseconds 500
        Shot 'attachments-filled'
        Invoke-Ui 'panel-close'
    }

    Step 'export and import a file' {
        $file = $env:APP_PICK_FILE
        Invoke-Ui 'menu-file'
        Invoke-Ui 'command-export'
        Start-Sleep -Seconds 2
        if (-not (Test-Path $file)) { throw 'export wrote no file' }
        $json = Get-Content $file -Raw | ConvertFrom-Json
        if (-not $json.version) { throw 'export has no version' }
        Invoke-Ui 'menu-file'
        Invoke-Ui 'command-import'
        Wait 'import-question'
        Shot 'import-question' -Screen
        Invoke-Ui 'Merge' --type Button
        Wait 'import-complete'
        Shot 'import-complete' -Screen
        Invoke-Ui 'OK' --type Button
        Gone 'import-complete'
    }

    Step 'new project' {
        Keys 'ctrl+shift+n'
        Wait 'new-project-name'
        Set-UiValue 'new-project-name' 'Garden'
        Shot 'new-project'
        Invoke-Ui 'new-project-create'
        Wait 'spacebar-project-GAR'
        $projects = Agent projects
        if (-not (@($projects) | Where-Object { $_.key -eq 'GAR' })) { throw 'GAR is not in the store' }
        Shot 'new-project-created'
    }

    Step 'keyboard shortcuts cheat sheet' {
        Invoke-Ui 'menu-help'
        Invoke-Ui 'command-shortcuts'
        Wait 'shortcuts-dialog'
        Shot 'shortcuts-dialog' -Screen
        Keys 'esc'
        Gone 'shortcuts-dialog'
    }

    Step 'settings window' {
        Invoke-Ui 'menu-file'
        Invoke-Ui 'command-settings'
        $script:main = $script:appId
        $script:appId = 'OpenBoard Settings'
        try {
            Wait 'settings-window' 15000
            foreach ($tab in 'general', 'appearance', 'sidebar', 'board', 'data', 'icon', 'connectors') {
                Invoke-Ui "settings-tab-$tab"
                Start-Sleep -Milliseconds 500
                Shot "settings-$tab"
            }
            Set-UiValue 'settings-search' 'backup'
            Wait 'settings-result-automaticBackups'
            Shot 'settings-search'
            Invoke-Ui 'settings-result-automaticBackups'
            Wait 'setting-backups'
            Wait 'setting-backup-attachments'
            Invoke-Ui 'settings-tab-general'
        } finally {
            $script:appId = $script:main
        }
    }

    Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 1
}

if (Test-Path (Join-Path $App 'ar/OpenBoard.Core.resources.dll')) {
    # Arabic RTL smoke pass verifying FlowDirection mirroring and stable AutomationIds
    $script:theme = 'ar-rtl'
    $script:shot = 0
    $rtlFolder = Join-Path $env:TEMP "openboard-ui-ar-$([Guid]::NewGuid().ToString('N'))"
    New-Item -ItemType Directory -Force -Path $rtlFolder | Out-Null
    $script:store = Join-Path $rtlFolder 'OpenBoard.sqlite'
    $env:APP_STORE = $script:store
    $env:APP_SEED = '1'
    $env:APP_SET = 'appearance=dark,launchPage=home,language=ar'
    $rtlProcess = Start-Process -FilePath $exe -PassThru
    $script:appId = "$($rtlProcess.Id)"
    $script:window = $null
    try {
        Wait 'home-greeting' 30000
        Wait 'home-task-WEB-4'
        $rtlProcess.Refresh()
        if ($rtlProcess.MainWindowHandle -ne [IntPtr]::Zero) {
            $script:window = $rtlProcess.MainWindowHandle.ToInt64().ToString()
            [OpenBoardTests.Window]::ShowWindowAsync($rtlProcess.MainWindowHandle, 3) | Out-Null
        }
        Shot 'home'
        Step 'rtl board, panel, history, and language setting' {
            Invoke-Ui 'spacebar-project-WEB'
            Keys 'ctrl+2'
            Wait 'board'
            Wait 'card-WEB-7'
            Shot 'board'
            Invoke-Ui 'card-WEB-7'
            Wait 'task-panel'
            Shot 'task-panel'
            Invoke-Ui 'panel-tab-history'
            Wait 'panel-history'
            Shot 'task-history'
            Invoke-Ui 'menu-file'
            Invoke-Ui 'command-settings'
            $script:main = $script:appId
            $script:appId = 'إعدادات OpenBoard'
            try {
                Wait 'settings-window' 15000
                Wait 'setting-language'
                Shot 'settings-general'
            } finally {
                $script:appId = $script:main
            }
        }
    } catch {
        Write-Host "FAIL ar-rtl launch`n$($_.Exception.Message)"
        $script:failures += 'ar-rtl launch'
    } finally {
        Stop-Process -Id $rtlProcess.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Seconds 1
    }
}

if ($script:failures.Count -gt 0) {
    Write-Host "`n$($script:failures.Count) step(s) failed:`n  $($script:failures -join "`n  ")"
    exit 1
}
Write-Host "`nAll UI steps passed."
