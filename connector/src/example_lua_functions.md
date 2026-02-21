```rs
#[lua_function]
unsafe fn validate_key(lua: gmod::lua::State) -> i32 {
    let validation_key = &lua.check_string(1);
    let license = &lua.check_string(2);

    if !key_validation(validation_key) {
        print(&format!("Invalid Verification Key Received for license {} : {}", license, validation_key.to_string().red()));
        print("Please contact the management of seb-roleplay.de for a valid license or further informations.");
        return 0;
    }

    env::set_var("Content Protector:", "&T");
    print("Successfully Verified License");
    print("Loading Protected Content...");

    lua.get_global(lua_string!("hook"));
    lua.get_field(-1, lua_string!("Run"));
    lua.push_string("Content Protector: Execute");
    lua.call(1, 0);
    return 0;
}

#[lua_function]
unsafe fn load(lua: gmod::lua::State) -> i32 {
    let value = env::var("Content Protector:").unwrap_or("Not Set".to_string());
    if value != "&T" {
        lua.get_global(lua_string!("error"));
        lua.push_string("attempt to call global 'SEBRP_Load' (a nil value)");
        lua.call(1, 0);
        return 0;
    }

    let file_path = &lua.check_string(1);
    let file_name = file_path.split("/").last().unwrap();

    let file_extension = file_name.split(".").last().unwrap();
    if !(file_extension == "seb" || file_extension == "lua") {
        print(&format!("Invalid File Extension: {}", file_extension));
        print(&format!("Refusing to Load File: {}", file_name));
        return 0;
    }

    glua_handler::include(lua, file_path);
    return 0;
}
```