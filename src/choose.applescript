on run argv
    set promptText to item 2 of argv
    set startFolder to path to home folder
    if (count of argv) > 2 then set startFolder to POSIX file (item 3 of argv) as alias
    try
        activate
        if item 1 of argv is "folder" then
            set selectedItem to choose folder with prompt promptText default location startFolder
        else
            set selectedItem to choose file with prompt promptText default location startFolder
        end if
        return POSIX path of selectedItem
    on error number -128
        return ""
    end try
end run
